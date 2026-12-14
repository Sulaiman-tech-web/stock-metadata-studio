// Release builds on Windows are GUI apps (no console window).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ai;
#[cfg(windows)]
mod desktop;
mod config;
mod export;
mod local_engine;
mod models;

use axum::{
    Json, Router,
    body::Body,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use serde::Deserialize;
use serde_json::json;
use std::{net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::{RwLock, Semaphore};

const INDEX_HTML: &str = include_str!("../web/index.html");
/// Max request body: a 1600px JPEG preview is ~0.5–1.5 MB as base64.
const BODY_LIMIT: usize = 15 * 1024 * 1024;
/// Hard cap of concurrent outbound AI calls regardless of what the UI asks for.
const MAX_INFLIGHT_AI: usize = 6;

struct AppState {
    config: RwLock<config::Config>,
    config_path: PathBuf,
    http: reqwest::Client,
    ai_slots: Semaphore,
    port: u16,
}

type Shared = Arc<AppState>;

fn err(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

// ---------------------------------------------------------------- security

/// Only accept requests addressed to our own loopback origin. Blocks DNS-rebinding and
/// cross-site requests from other websites trying to use the locally stored API keys.
async fn guard_host(State(state): State<Shared>, req: Request, next: Next) -> Response {
    let allowed = [
        format!("127.0.0.1:{}", state.port),
        format!("localhost:{}", state.port),
        format!("[::1]:{}", state.port),
    ];
    let host_ok = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok())
        .is_some_and(|h| allowed.iter().any(|a| a.eq_ignore_ascii_case(h)));
    let origin_ok = match req.headers().get(header::ORIGIN).and_then(|o| o.to_str().ok()) {
        None => true,
        Some(origin) => allowed.iter().any(|a| origin.eq_ignore_ascii_case(&format!("http://{a}"))),
    };
    if !host_ok || !origin_ok {
        return err(StatusCode::FORBIDDEN, "Akses ditolak: hanya dari http://127.0.0.1 atau http://localhost.");
    }
    let mut resp = next.run(req).await;
    let h = resp.headers_mut();
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    h.insert("x-frame-options", HeaderValue::from_static("DENY"));
    h.insert("referrer-policy", HeaderValue::from_static("no-referrer"));
    resp
}

// ---------------------------------------------------------------- handlers

async fn home() -> Response {
    let mut resp = Html(INDEX_HTML).into_response();
    resp.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; style-src 'self' 'unsafe-inline'; script-src 'self' 'unsafe-inline'; connect-src 'self'; frame-ancestors 'none'",
        ),
    );
    resp
}

async fn health() -> impl IntoResponse {
    Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION") }))
}

async fn categories() -> impl IntoResponse {
    let list: Vec<_> = models::ADOBE_CATEGORIES
        .iter()
        .map(|(id, en, idn)| json!({ "id": id, "en": en, "id_label": idn }))
        .collect();
    Json(json!({ "categories": list }))
}

fn settings_view(cfg: &config::Config) -> serde_json::Value {
    let provider = |p: &str| {
        let c = cfg.provider_cfg(p);
        json!({
            "model": c.model,
            "has_key": !cfg.effective_key(p).is_empty(),
            "key_source": cfg.key_source(p),
            "key_hint": config::mask_key(&cfg.effective_key(p)),
        })
    };
    json!({
        "provider": cfg.provider,
        "concurrency": cfg.concurrency,
        "providers": {
            "gemini": provider("gemini"),
            "openai": provider("openai"),
            "anthropic": provider("anthropic"),
        }
    })
}

async fn get_settings(State(state): State<Shared>) -> impl IntoResponse {
    Json(settings_view(&*state.config.read().await))
}

#[derive(Deserialize)]
struct ProviderUpdate {
    #[serde(default)]
    model: Option<String>,
    /// Non-empty → replace the saved key. Omitted/empty → keep.
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    clear_key: bool,
}

#[derive(Deserialize)]
struct SettingsUpdate {
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    concurrency: Option<usize>,
    #[serde(default)]
    gemini: Option<ProviderUpdate>,
    #[serde(default)]
    openai: Option<ProviderUpdate>,
    #[serde(default)]
    anthropic: Option<ProviderUpdate>,
}

async fn update_settings(State(state): State<Shared>, Json(upd): Json<SettingsUpdate>) -> Response {
    let mut cfg = state.config.write().await;
    let mut next = cfg.clone();
    if let Some(p) = upd.provider {
        next.provider = p;
    }
    if let Some(c) = upd.concurrency {
        next.concurrency = c;
    }
    for (name, u) in [("gemini", upd.gemini), ("openai", upd.openai), ("anthropic", upd.anthropic)] {
        let Some(u) = u else { continue };
        let pc = next.provider_cfg_mut(name);
        if let Some(m) = u.model {
            pc.model = m;
        }
        if u.clear_key {
            pc.api_key.clear();
        } else if let Some(k) = u.api_key.filter(|k| !k.trim().is_empty()) {
            if k.chars().any(char::is_control) || k.len() > 512 {
                return err(StatusCode::BAD_REQUEST, "Format API key tidak valid.");
            }
            pc.api_key = k.trim().to_string();
        }
    }
    let next = next.normalized();
    if let Err(e) = config::save(&state.config_path, &next).await {
        return err(StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal menyimpan pengaturan: {e}"));
    }
    *cfg = next;
    Json(settings_view(&cfg)).into_response()
}

#[derive(Deserialize)]
struct ImagePayload {
    mime: String,
    data: String,
}

#[derive(Deserialize)]
struct AnalyzeRequest {
    #[serde(default)]
    filename: String,
    #[serde(default)]
    hint: String,
    #[serde(default)]
    image: Option<ImagePayload>,
    /// "ai" | "local"
    #[serde(default)]
    engine: String,
    #[serde(default)]
    options: models::Options,
}

async fn analyze(State(state): State<Shared>, Json(req): Json<AnalyzeRequest>) -> Response {
    if req.engine != "ai" {
        if req.hint.trim().is_empty() && req.filename.trim().is_empty() {
            return err(StatusCode::BAD_REQUEST, "Isi petunjuk atau nama file untuk mesin lokal.");
        }
        return Json(local_engine::generate(&req.hint, &req.filename, &req.options)).into_response();
    }

    if let Some(img) = &req.image {
        if !["image/jpeg", "image/png", "image/webp"].contains(&img.mime.as_str()) {
            return err(StatusCode::BAD_REQUEST, "Format pratinjau gambar tidak didukung.");
        }
        if img.data.is_empty() || !img.data.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=') {
            return err(StatusCode::BAD_REQUEST, "Data gambar bukan base64 yang valid.");
        }
    } else if req.hint.trim().is_empty() && req.filename.trim().is_empty() {
        return err(StatusCode::BAD_REQUEST, "Tidak ada gambar maupun petunjuk untuk dianalisis.");
    }

    let (provider, model, key) = {
        let cfg = state.config.read().await;
        let p = cfg.provider.clone();
        (p.clone(), cfg.provider_cfg(&p).model.clone(), cfg.effective_key(&p))
    };

    let Ok(_permit) = state.ai_slots.acquire().await else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "Server sedang berhenti.");
    };
    let job = ai::AiJob {
        provider: &provider,
        model: &model,
        api_key: &key,
        image: req.image.as_ref().map(|i| ai::ImageInput { mime: &i.mime, data_b64: &i.data }),
        hint: &req.hint,
        filename: &req.filename,
        options: &req.options,
    };
    match ai::generate(&state.http, &job).await {
        Ok(meta) => Json(meta).into_response(),
        Err(e) => {
            let status = match e.status {
                Some(401 | 403) => StatusCode::UNAUTHORIZED,
                Some(429) => StatusCode::TOO_MANY_REQUESTS,
                Some(400 | 404) => StatusCode::BAD_REQUEST,
                _ if key.is_empty() => StatusCode::BAD_REQUEST,
                _ => StatusCode::BAD_GATEWAY,
            };
            err(status, e.message)
        }
    }
}

/// Cheap connectivity check for the settings dialog: text-only request, no image.
async fn test_settings(State(state): State<Shared>) -> Response {
    let options = models::Options { language: "en".into(), asset_type: "photo".into(), keyword_target: 10, ..Default::default() };
    let (provider, model, key) = {
        let cfg = state.config.read().await;
        let p = cfg.provider.clone();
        (p.clone(), cfg.provider_cfg(&p).model.clone(), cfg.effective_key(&p))
    };
    let job = ai::AiJob { provider: &provider, model: &model, api_key: &key, image: None, hint: "a red apple on a wooden table", filename: "", options: &options };
    match ai::generate(&state.http, &job).await {
        Ok(meta) => Json(json!({ "ok": true, "provider": provider, "model": model, "sample_title": meta.title })).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e.message),
    }
}

/// Live Gemini model list from the user's account (so new releases appear without an app update).
async fn list_models(State(state): State<Shared>) -> Response {
    let key = state.config.read().await.effective_key("gemini");
    match ai::list_gemini_models(&state.http, &key).await {
        Ok(models) => Json(json!({ "provider": "gemini", "models": models })).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e.message),
    }
}

async fn export_csv(Json(req): Json<export::ExportRequest>) -> Response {
    match export::build(&req) {
        Ok(file) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "text/csv; charset=utf-8")
            .header(header::CONTENT_DISPOSITION, format!("attachment; filename=\"{}\"", file.filename))
            .body(Body::from(file.body))
            .unwrap_or_else(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Gagal membuat CSV.")),
        Err(message) => err(StatusCode::BAD_REQUEST, message),
    }
}

// ---------------------------------------------------------------- startup

/// Browser mode (Linux/macOS, or `--browser` on Windows): open the UI in the default browser.
fn open_browser(url: &str) {
    if std::env::var_os("NO_BROWSER").is_some() {
        return;
    }
    #[cfg(target_os = "windows")]
    desktop::open_external(url);
    #[cfg(target_os = "macos")]
    let _ = std::process::Command::new("open").arg(url).spawn();
    #[cfg(all(unix, not(target_os = "macos")))]
    if std::process::Command::new("xdg-open").arg(url).spawn().is_err() {
        println!("Buka manual di browser: {url}");
    }
}

/// Default port for the browser/server mode.
const SERVER_PORT: u16 = 3000;
/// Desktop app port: uncommon, and fixed so the WebView origin (and its saved data) stays stable.
#[cfg_attr(not(windows), allow(dead_code))]
const DESKTOP_PORT: u16 = 47821;

/// Bind 127.0.0.1 on `PORT` (env) or `preferred`, trying the next 9 ports if busy.
async fn bind(preferred: u16) -> Result<(tokio::net::TcpListener, u16), String> {
    let preferred: u16 = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(preferred);
    for port in preferred..preferred.saturating_add(10) {
        if let Ok(listener) = tokio::net::TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], port))).await {
            return Ok((listener, port));
        }
    }
    Err(format!("Gagal membuka port {preferred}–{}. Tutup aplikasi lain atau set PORT.", preferred.saturating_add(9)))
}

/// Run the HTTP server until Ctrl+C (or until the process exits, in desktop mode).
async fn serve(listener: tokio::net::TcpListener, port: u16) {
    let config_path = config::config_path();
    let cfg = config::load(&config_path);
    let http = match reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(15))
        .timeout(Duration::from_secs(120))
        .user_agent(concat!("stock-metadata-studio/", env!("CARGO_PKG_VERSION")))
        .build()
    {
        Ok(c) => c,
        Err(e) => {
            eprintln!("Gagal menyiapkan HTTP client: {e}");
            return;
        }
    };
    let state = Arc::new(AppState {
        config: RwLock::new(cfg),
        config_path: config_path.clone(),
        http,
        ai_slots: Semaphore::new(MAX_INFLIGHT_AI),
        port,
    });
    println!("  Pengaturan: {}", config_path.display());
    if let Err(e) = axum::serve(listener, build_app(state))
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
            println!("\nServer dihentikan.");
        })
        .await
    {
        eprintln!("Server berhenti karena kesalahan: {e}");
    }
}

fn run_browser_mode() {
    let rt = tokio::runtime::Builder::new_multi_thread().enable_all().build().expect("Gagal menyiapkan runtime");
    rt.block_on(async {
        let (listener, port) = match bind(SERVER_PORT).await {
            Ok(v) => v,
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        };
        let url = format!("http://127.0.0.1:{port}");
        println!("\n  Stock Metadata Studio v{}", env!("CARGO_PKG_VERSION"));
        println!("  ➜ {url}");
        println!("  Tekan Ctrl+C untuk berhenti.\n");
        open_browser(&url);
        serve(listener, port).await;
    });
}

fn build_app(state: Shared) -> Router {
    Router::new()
        .route("/", get(home))
        .route("/api/health", get(health))
        .route("/api/categories", get(categories))
        .route("/api/settings", get(get_settings).post(update_settings))
        .route("/api/settings/test", post(test_settings))
        .route("/api/models", get(list_models))
        .route("/api/analyze", post(analyze))
        .route("/api/export", post(export_csv))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        .layer(middleware::from_fn_with_state(state.clone(), guard_host))
        .with_state(state)
}

fn main() {
    // Windows: native app window by default; `--browser` keeps the old server + browser mode.
    #[cfg(windows)]
    if !std::env::args().any(|a| a == "--browser" || a == "--server") {
        desktop::run();
        return;
    }
    run_browser_mode();
}
