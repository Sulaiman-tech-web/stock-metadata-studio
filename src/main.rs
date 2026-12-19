// Release builds on Windows are GUI apps (no console window).
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod ai;
mod config;
#[cfg(windows)]
mod desktop;
mod embed;
mod export;
mod external;
mod ffmpeg;
mod ghostscript;
mod library;
mod local_engine;
mod models;
mod platforms;
mod providers;
mod quality;
mod storage;
mod thumbnail;

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path as UrlPath, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware::{self, Next},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
};
use base64::Engine as _;
use serde::Deserialize;
use serde_json::json;
use std::{collections::HashMap, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};
use tokio::sync::{Mutex, RwLock, Semaphore};

const INDEX_HTML: &str = include_str!("../web/index.html");
const APP_JS: &str = include_str!("../web/app.js");
const STYLE_CSS: &str = include_str!("../web/style.css");
/// Default request body cap (JSON payloads, legacy base64 previews).
const BODY_LIMIT: usize = 15 * 1024 * 1024;
/// The workspace document for thousands of assets can be a few MB.
const WORKSPACE_LIMIT: usize = 64 * 1024 * 1024;
/// Hard cap of concurrent outbound AI calls regardless of what the UI asks for.
const MAX_INFLIGHT_AI: usize = 6;
/// Concurrent image decodes (CPU + RAM bound: a 50 MP JPEG needs ~150 MB while decoding).
const MAX_DECODES: usize = 3;

struct AppState {
    config: RwLock<config::Config>,
    config_path: PathBuf,
    http: reqwest::Client,
    ai_slots: Semaphore,
    decode_slots: Semaphore,
    port: u16,
    workspace: storage::Workspace,
    workspace_lock: Mutex<()>,
    registry: RwLock<library::Registry>,
    cache: Arc<library::Cache>,
}

type Shared = Arc<AppState>;

fn err(status: StatusCode, message: impl Into<String>) -> Response {
    (status, Json(json!({ "error": message.into() }))).into_response()
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> Result<T, Response> {
    tokio::task::spawn_blocking(f).await.map_err(|_| err(StatusCode::INTERNAL_SERVER_ERROR, "Tugas latar belakang gagal."))
}

// ---------------------------------------------------------------- security

/// Only accept requests addressed to our own loopback origin. Blocks DNS-rebinding and
/// cross-site requests from other websites trying to use the locally stored API keys or to
/// read/write local files through folder mode.
async fn guard_host(State(state): State<Shared>, req: Request, next: Next) -> Response {
    let allowed = [format!("127.0.0.1:{}", state.port), format!("localhost:{}", state.port), format!("[::1]:{}", state.port)];
    let host_ok = req.headers().get(header::HOST).and_then(|h| h.to_str().ok()).is_some_and(|h| allowed.iter().any(|a| a.eq_ignore_ascii_case(h)));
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

// ---------------------------------------------------------------- static

async fn home() -> Response {
    let mut resp = Html(INDEX_HTML).into_response();
    resp.headers_mut().insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static(
            "default-src 'self'; img-src 'self' data: blob:; media-src 'self' blob:; style-src 'self' 'unsafe-inline'; script-src 'self'; connect-src 'self'; frame-ancestors 'none'",
        ),
    );
    resp.headers_mut().insert(header::CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    resp
}

fn static_asset(body: &'static str, mime: &'static str) -> Response {
    ([(header::CONTENT_TYPE, mime), (header::CACHE_CONTROL, "no-cache")], body).into_response()
}

async fn app_js() -> Response {
    static_asset(APP_JS, "text/javascript; charset=utf-8")
}

async fn style_css() -> Response {
    static_asset(STYLE_CSS, "text/css; charset=utf-8")
}

// ---------------------------------------------------------------- info

async fn health() -> impl IntoResponse {
    Json(json!({ "ok": true, "version": env!("CARGO_PKG_VERSION"), "folder_picker": cfg!(windows) }))
}

async fn categories() -> impl IntoResponse {
    let list: Vec<_> = models::ADOBE_CATEGORIES.iter().map(|(id, en, idn)| json!({ "id": id, "en": en, "id_label": idn })).collect();
    Json(json!({ "categories": list }))
}

async fn list_platforms() -> impl IntoResponse {
    Json(json!({ "platforms": platforms::PLATFORMS }))
}

// ---------------------------------------------------------------- settings

fn settings_view(cfg: &config::Config) -> serde_json::Value {
    let mut list = serde_json::Map::new();
    for spec in providers::PROVIDERS {
        let c = cfg.provider_cfg(spec.id);
        let key = cfg.effective_key(spec.id);
        list.insert(
            spec.id.to_string(),
            json!({
                "label": spec.label,
                "protocol": spec.protocol,
                "model": c.model,
                "default_model": spec.default_model,
                "has_key": !key.is_empty(),
                "key_required": spec.key_required,
                "usable": cfg.is_usable(spec.id),
                "key_source": cfg.key_source(spec.id),
                "key_hint": config::mask_key(&key),
                "custom_base": spec.custom_base,
                "base_url": providers::resolve_base_url(spec, &c.base_url),
                "default_base_url": spec.base_url,
                "list_models": spec.list_models,
            }),
        );
    }
    json!({
        "provider": cfg.provider,
        "fallback": cfg.fallback,
        "max_fallbacks": config::MAX_FALLBACKS,
        "concurrency": cfg.concurrency,
        "preview_px": cfg.preview_px,
        "prices": cfg.prices,
        "order": providers::PROVIDERS.iter().map(|p| p.id).collect::<Vec<_>>(),
        "ghostscript": ghostscript::info(),
        "ffmpeg": ffmpeg::info(),
        "providers": list,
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
    /// Editable-endpoint providers only. Empty → back to the default endpoint.
    #[serde(default)]
    base_url: Option<String>,
}

#[derive(Deserialize)]
struct PriceUpdate {
    model: String,
    input: f64,
    output: f64,
}

#[derive(Deserialize)]
struct SettingsUpdate {
    #[serde(default)]
    provider: Option<String>,
    #[serde(default)]
    concurrency: Option<usize>,
    #[serde(default)]
    preview_px: Option<u32>,
    /// Set (or clear, with zeros) the price of one model.
    #[serde(default)]
    price: Option<PriceUpdate>,
    #[serde(default)]
    fallback: Option<Vec<String>>,
    /// Provider id → changes for that provider.
    #[serde(default)]
    providers: std::collections::BTreeMap<String, ProviderUpdate>,
}

async fn update_settings(State(state): State<Shared>, Json(upd): Json<SettingsUpdate>) -> Response {
    let mut cfg = state.config.write().await;
    let mut next = cfg.clone();
    if let Some(p) = upd.provider {
        if providers::get(&p).is_none() {
            return err(StatusCode::BAD_REQUEST, "Penyedia AI tidak dikenal.");
        }
        next.provider = p;
    }
    if let Some(f) = upd.fallback {
        next.fallback = f;
    }
    if let Some(c) = upd.concurrency {
        next.concurrency = c;
    }
    if let Some(px) = upd.preview_px {
        next.preview_px = px;
    }
    if let Some(p) = upd.price {
        // normalized() drops zero/invalid prices, so zeros clear the entry.
        next.prices.insert(p.model.trim().to_string(), config::Price { input: p.input, output: p.output });
    }
    for (name, u) in upd.providers {
        let Some(spec) = providers::get(&name) else {
            return err(StatusCode::BAD_REQUEST, "Penyedia AI tidak dikenal.");
        };
        if let Some(b) = u.base_url.as_deref().map(str::trim).filter(|b| !b.is_empty())
            && (!spec.custom_base || !providers::valid_base_url(b))
        {
            return err(StatusCode::BAD_REQUEST, "Alamat endpoint harus diawali http:// atau https:// dan tanpa spasi.");
        }
        let pc = next.provider_cfg_mut(name.as_str());
        if let Some(b) = u.base_url {
            // Storing the default endpoint verbatim would pin it; keep "" for "use default".
            let b = b.trim().trim_end_matches('/');
            pc.base_url = if b == spec.base_url { String::new() } else { b.to_string() };
        }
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

// ---------------------------------------------------------------- workspace

async fn get_workspace(State(state): State<Shared>) -> Response {
    let st = state.clone();
    match blocking(move || st.workspace.load()).await {
        Ok(doc) => Json(doc).into_response(),
        Err(r) => r,
    }
}

async fn put_workspace(State(state): State<Shared>, Json(doc): Json<serde_json::Value>) -> Response {
    if !doc.is_object() || !doc.get("items").is_some_and(|v| v.is_array()) {
        return err(StatusCode::BAD_REQUEST, "Dokumen workspace tidak valid.");
    }
    // Serialise writers: two overlapping saves must not interleave their temp files.
    let _guard = state.workspace_lock.lock().await;
    let st = state.clone();
    match blocking(move || st.workspace.save(&doc)).await {
        Ok(Ok(())) => Json(json!({ "ok": true })).into_response(),
        Ok(Err(e)) => err(StatusCode::INTERNAL_SERVER_ERROR, format!("Gagal menyimpan workspace: {e}")),
        Err(r) => r,
    }
}

// ---------------------------------------------------------------- folder mode & assets

#[derive(Deserialize)]
struct ScanRequest {
    path: String,
    #[serde(default)]
    recursive: bool,
    #[serde(default)]
    read_embedded: bool,
}

async fn folder_scan(State(state): State<Shared>, Json(req): Json<ScanRequest>) -> Response {
    let path = PathBuf::from(req.path.trim().trim_matches('"'));
    if path.as_os_str().is_empty() {
        return err(StatusCode::BAD_REQUEST, "Isi path folder.");
    }
    let (recursive, read_embedded) = (req.recursive, req.read_embedded);
    let result = match blocking(move || library::scan(&path, recursive, read_embedded)).await {
        Ok(r) => r,
        Err(r) => return r,
    };
    let (assets, entries, truncated) = match result {
        Ok(v) => v,
        Err(e) => return err(StatusCode::BAD_REQUEST, e),
    };
    {
        let mut reg = state.registry.write().await;
        reg.insert_all(entries);
        if let Err(e) = reg.save() {
            eprintln!("Gagal menyimpan registri aset: {e}");
        }
    }
    Json(json!({ "assets": assets, "truncated": truncated, "limit": library::MAX_SCAN_FILES })).into_response()
}

/// Native folder dialog (Windows desktop). Other platforms type the path.
async fn folder_pick() -> Response {
    #[cfg(windows)]
    {
        let picked = blocking(|| rfd::FileDialog::new().set_title("Pilih folder aset").pick_folder()).await;
        return match picked {
            Ok(p) => Json(json!({ "path": p.map(|p| p.to_string_lossy().into_owned()) })).into_response(),
            Err(r) => r,
        };
    }
    #[cfg(not(windows))]
    err(StatusCode::NOT_IMPLEMENTED, "Dialog folder hanya tersedia di aplikasi Windows. Ketik path folder.")
}

/// Make sure a folder-mode asset has a cached preview. Returns its dHash when it was built now.
async fn ensure_preview(state: &Shared, uid: &str) -> Result<Option<library::PreviewInfo>, String> {
    if !storage::valid_uid(uid) {
        return Err("ID aset tidak valid.".into());
    }
    if state.cache.has_preview(uid) {
        return Ok(None);
    }
    let source = state.registry.read().await.get(uid).and_then(|e| e.preview_path.clone());
    // Raster files, and EPS/AI (embedded thumbnail). SVG/video are rendered by the browser.
    let Some(src) = source.filter(|p| {
        let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase();
        library::kind_for(&ext) == "photo" || ext == "eps" || ext == "ai" || (library::VIDEO_EXT.contains(&ext.as_str()) && ffmpeg::info().is_some())
    }) else {
        return Err("Pratinjau belum ada.".into());
    };
    let _slot = state.decode_slots.acquire().await.map_err(|_| "Server sedang berhenti.".to_string())?;
    if state.cache.has_preview(uid) {
        return Ok(None); // built by a concurrent request while we waited
    }
    let cache = state.cache.clone();
    let uid = uid.to_string();
    tokio::task::spawn_blocking(move || cache.store_from_file(&uid, &src)).await.map_err(|_| "Tugas latar belakang gagal.".to_string())?.map(Some)
}

#[derive(Deserialize)]
struct EnsureRequest {
    uids: Vec<String>,
}

/// Build previews for a batch of folder assets (the UI calls this in chunks after a scan, so it
/// can show progress and store each dHash).
async fn assets_ensure(State(state): State<Shared>, Json(req): Json<EnsureRequest>) -> Response {
    if req.uids.len() > 200 {
        return err(StatusCode::BAD_REQUEST, "Maksimal 200 aset per permintaan.");
    }
    let tasks = req.uids.into_iter().map(|uid| {
        let st = state.clone();
        async move {
            let r = match ensure_preview(&st, &uid).await {
                Ok(Some(info)) => json!({ "ok": true, "dhash": info.dhash, "source": info.source }),
                Ok(None) => {
                    let cache = st.cache.clone();
                    let u = uid.clone();
                    let dhash = tokio::task::spawn_blocking(move || cache.dhash(&u)).await.ok().flatten();
                    json!({ "ok": true, "dhash": dhash })
                }
                Err(e) => json!({ "ok": false, "error": e }),
            };
            (uid, r)
        }
    });
    let results: HashMap<String, serde_json::Value> = futures_join_all(tasks).await.into_iter().collect();
    Json(json!({ "results": results })).into_response()
}

/// Minimal join_all (avoids pulling in the `futures` crate for one call site).
async fn futures_join_all<F: std::future::Future + Send + 'static>(futs: impl IntoIterator<Item = F>) -> Vec<F::Output>
where
    F::Output: Send + 'static,
{
    let handles: Vec<_> = futs.into_iter().map(tokio::spawn).collect();
    let mut out = Vec::with_capacity(handles.len());
    for h in handles {
        if let Ok(v) = h.await {
            out.push(v);
        }
    }
    out
}

async fn asset_thumb(State(state): State<Shared>, UrlPath(uid): UrlPath<String>) -> Response {
    if let Err(e) = ensure_preview(&state, &uid).await {
        return err(StatusCode::NOT_FOUND, e);
    }
    let cache = state.cache.clone();
    match blocking(move || cache.thumb(&uid)).await {
        Ok(Ok(bytes)) => ([(header::CONTENT_TYPE, "image/jpeg"), (header::CACHE_CONTROL, "no-cache")], bytes).into_response(),
        Ok(Err(e)) => err(StatusCode::NOT_FOUND, e),
        Err(r) => r,
    }
}

/// Original file of a folder-mode asset, for browser-side rendering of SVG/video previews.
/// Only paths registered by a scan are served; Range requests work (video seeking).
async fn asset_raw(State(state): State<Shared>, UrlPath(uid): UrlPath<String>, req: Request) -> Response {
    use tower::ServiceExt;
    let Some(entry) = state.registry.read().await.get(&uid).cloned() else {
        return err(StatusCode::NOT_FOUND, "Aset tidak terdaftar. Pindai ulang foldernya.");
    };
    let path = entry.preview_path.unwrap_or(entry.path);
    match tower_http::services::ServeFile::new(path).oneshot(req).await {
        Ok(resp) => resp.into_response(),
        Err(e) => err(StatusCode::INTERNAL_SERVER_ERROR, e.to_string()),
    }
}

async fn asset_preview_upload(State(state): State<Shared>, UrlPath(uid): UrlPath<String>, body: Bytes) -> Response {
    if !storage::valid_uid(&uid) {
        return err(StatusCode::BAD_REQUEST, "ID aset tidak valid.");
    }
    let Ok(_slot) = state.decode_slots.acquire().await else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "Server sedang berhenti.");
    };
    let cache = state.cache.clone();
    match blocking(move || cache.store_upload(&uid, &body)).await {
        Ok(Ok(info)) => Json(json!({ "ok": true, "dhash": info.dhash })).into_response(),
        Ok(Err(e)) => err(StatusCode::BAD_REQUEST, e),
        Err(r) => r,
    }
}

/// Original file the browser could not decode (TIFF, EPS/AI): the server builds the preview.
async fn asset_source_upload(State(state): State<Shared>, UrlPath(uid): UrlPath<String>, body: Bytes) -> Response {
    if !storage::valid_uid(&uid) {
        return err(StatusCode::BAD_REQUEST, "ID aset tidak valid.");
    }
    let Ok(_slot) = state.decode_slots.acquire().await else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "Server sedang berhenti.");
    };
    let cache = state.cache.clone();
    match blocking(move || cache.store_source(&uid, &body)).await {
        Ok(Ok(info)) => Json(json!({ "ok": true, "dhash": info.dhash, "source": info.source })).into_response(),
        Ok(Err(e)) => err(StatusCode::UNPROCESSABLE_ENTITY, e),
        Err(r) => r,
    }
}

/// Largest dropped video accepted for server-side frame extraction (streamed to disk).
const MAX_VIDEO_BYTES: u64 = 16 * 1024 * 1024 * 1024;

/// Dropped video the browser could not decode: streamed to a temp file (never held in
/// memory: 4K clips are gigabytes), then FFmpeg extracts a frame.
async fn asset_video_upload(State(state): State<Shared>, UrlPath(uid): UrlPath<String>, body: axum::body::Body) -> Response {
    use http_body_util::BodyExt;
    use tokio::io::AsyncWriteExt;
    if !storage::valid_uid(&uid) {
        return err(StatusCode::BAD_REQUEST, "ID aset tidak valid.");
    }
    if ffmpeg::info().is_none() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "FFmpeg tidak terpasang.");
    }
    // ".tmpvideo" routes the file to FFmpeg whatever the original container was.
    let tmp = external::temp_path("video", "tmpvideo");
    let written: Result<(), String> = async {
        let mut file = tokio::fs::File::create(&tmp).await.map_err(|e| format!("Gagal membuat file sementara: {e}"))?;
        let mut body = body;
        let mut total = 0u64;
        while let Some(frame) = body.frame().await {
            let frame = frame.map_err(|e| format!("Upload terputus: {e}"))?;
            if let Ok(data) = frame.into_data() {
                total += data.len() as u64;
                if total > MAX_VIDEO_BYTES {
                    return Err("Video terlalu besar (maks. 16 GB).".into());
                }
                file.write_all(&data).await.map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
            }
        }
        file.flush().await.map_err(|e| format!("Gagal menulis file sementara: {e}"))
    }
    .await;
    if let Err(e) = written {
        let _ = tokio::fs::remove_file(&tmp).await;
        return err(StatusCode::BAD_REQUEST, e);
    }
    let Ok(_slot) = state.decode_slots.acquire().await else {
        let _ = tokio::fs::remove_file(&tmp).await;
        return err(StatusCode::SERVICE_UNAVAILABLE, "Server sedang berhenti.");
    };
    let cache = state.cache.clone();
    let path = tmp.clone();
    let result = blocking(move || cache.store_from_file(&uid, &path)).await;
    let _ = tokio::fs::remove_file(&tmp).await;
    match result {
        Ok(Ok(info)) => Json(json!({ "ok": true, "dhash": info.dhash, "source": info.source })).into_response(),
        Ok(Err(e)) => err(StatusCode::UNPROCESSABLE_ENTITY, e.replace(&format!("{}: ", tmp.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()), "")),
        Err(r) => r,
    }
}

// ---------------------------------------------------------------- analyze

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
    /// Cached preview to send (preferred).
    #[serde(default)]
    asset_uid: Option<String>,
    /// Legacy inline base64 preview.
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

    let (chain, preview_px) = {
        let cfg = state.config.read().await;
        (cfg.chain(), cfg.preview_px)
    };

    let mut image: Option<(String, String)> = None;
    if let Some(uid) = req.asset_uid.as_deref().filter(|u| !u.is_empty()) {
        // No preview is fine when there is text to work from (the AI then reads text only).
        if let Err(e) = ensure_preview(&state, uid).await
            && req.hint.trim().is_empty()
            && req.filename.trim().is_empty()
        {
            return err(StatusCode::BAD_REQUEST, e);
        }
        let cache = state.cache.clone();
        let u = uid.to_string();
        if let Ok(Some(jpeg)) = blocking(move || cache.analysis_jpeg(&u, preview_px)).await {
            image = Some(("image/jpeg".into(), base64::engine::general_purpose::STANDARD.encode(jpeg)));
        }
    } else if let Some(img) = req.image {
        if !["image/jpeg", "image/png", "image/webp"].contains(&img.mime.as_str()) {
            return err(StatusCode::BAD_REQUEST, "Format pratinjau gambar tidak didukung.");
        }
        if img.data.is_empty() || !img.data.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=') {
            return err(StatusCode::BAD_REQUEST, "Data gambar bukan base64 yang valid.");
        }
        image = Some((img.mime, img.data));
    }
    if image.is_none() && req.hint.trim().is_empty() && req.filename.trim().is_empty() {
        return err(StatusCode::BAD_REQUEST, "Tidak ada gambar maupun petunjuk untuk dianalisis.");
    }

    let Ok(_permit) = state.ai_slots.acquire().await else {
        return err(StatusCode::SERVICE_UNAVAILABLE, "Server sedang berhenti.");
    };
    let image = image.as_ref().map(|(mime, data)| ai::ImageInput { mime, data_b64: data });
    match generate_with_fallback(&state.http, &chain, image, &req.hint, &req.filename, &req.options).await {
        Ok(meta) => Json(meta).into_response(),
        Err(e) => {
            let status = match e.status {
                Some(401 | 403) => StatusCode::UNAUTHORIZED,
                Some(429) => StatusCode::TOO_MANY_REQUESTS,
                Some(400 | 404) => StatusCode::BAD_REQUEST,
                None if !e.retryable => StatusCode::BAD_REQUEST,
                _ => StatusCode::BAD_GATEWAY,
            };
            err(status, e.message)
        }
    }
}

/// Errors after which another provider may succeed: rate limits, outages, network problems,
/// and account problems (bad key, no access to the model, unknown model).
fn should_fall_back(e: &ai::AiError) -> bool {
    e.retryable || matches!(e.status, Some(401..=404))
}

/// Try the primary provider, then each fallback. The first error is reported if all fail,
/// because it describes the provider the user chose.
async fn generate_with_fallback(
    http: &reqwest::Client,
    chain: &[config::Resolved],
    image: Option<ai::ImageInput<'_>>,
    hint: &str,
    filename: &str,
    options: &models::Options,
) -> Result<models::Metadata, ai::AiError> {
    let mut first_err: Option<(String, ai::AiError)> = None;
    for (i, r) in chain.iter().enumerate() {
        let job = ai::AiJob {
            provider: &r.provider,
            base_url: &r.base_url,
            model: &r.model,
            api_key: &r.api_key,
            image: image.as_ref().map(|img| ai::ImageInput { mime: img.mime, data_b64: img.data_b64 }),
            hint,
            filename,
            options,
        };
        match ai::generate(http, &job).await {
            Ok(mut meta) => {
                if let Some((failed, e)) = &first_err {
                    let label = providers::spec(&r.provider).label;
                    let why: String = e.message.chars().take(160).collect();
                    meta.warnings.insert(
                        0,
                        if options.is_id() {
                            format!("Dibuat oleh cadangan {label} karena {failed} gagal: {why}")
                        } else {
                            format!("Made by fallback {label} because {failed} failed: {why}")
                        },
                    );
                }
                return Ok(meta);
            }
            Err(e) => {
                let more = i + 1 < chain.len() && should_fall_back(&e);
                if first_err.is_none() {
                    first_err = Some((providers::spec(&r.provider).label.to_string(), e));
                } else if let Some((_, first)) = first_err.as_mut() {
                    let label = providers::spec(&r.provider).label;
                    first.message.push_str(&format!(" · Cadangan {label} juga gagal: {}", e.message.chars().take(160).collect::<String>()));
                }
                if !more {
                    break;
                }
            }
        }
    }
    Err(first_err.map(|(_, e)| e).unwrap_or_else(|| ai::AiError::fatal("Tidak ada penyedia AI yang dikonfigurasi.")))
}

/// Cheap connectivity check for the settings dialog: text-only request, no image.
async fn test_settings(State(state): State<Shared>) -> Response {
    let options = models::Options { language: "en".into(), asset_type: "photo".into(), keyword_target: 10, ..Default::default() };
    let r = {
        let cfg = state.config.read().await;
        cfg.resolved(&cfg.provider)
    };
    let (provider, model) = (&r.provider, &r.model);
    let job = ai::AiJob { provider, base_url: &r.base_url, model, api_key: &r.api_key, image: None, hint: "a red apple on a wooden table", filename: "", options: &options };
    match ai::generate(&state.http, &job).await {
        Ok(meta) => Json(json!({ "ok": true, "provider": provider, "model": model, "sample_title": meta.title, "usage": meta.usage })).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e.message),
    }
}

#[derive(Deserialize)]
struct ModelsQuery {
    #[serde(default)]
    provider: Option<String>,
}

/// Live model list from the provider (so new releases appear without an app update).
async fn list_models(State(state): State<Shared>, axum::extract::Query(q): axum::extract::Query<ModelsQuery>) -> Response {
    let r = {
        let cfg = state.config.read().await;
        let p = q.provider.filter(|p| providers::get(p).is_some()).unwrap_or_else(|| cfg.provider.clone());
        cfg.resolved(&p)
    };
    match ai::list_models(&state.http, &r.provider, &r.base_url, &r.api_key).await {
        Ok(models) => Json(json!({ "provider": r.provider, "models": models })).into_response(),
        Err(e) => err(StatusCode::BAD_REQUEST, e.message),
    }
}

// ---------------------------------------------------------------- quality, export, embed

async fn quality_check(Json(req): Json<quality::QcRequest>) -> Response {
    match blocking(move || quality::run(&req)).await {
        Ok(Ok(r)) => Json(r).into_response(),
        Ok(Err(e)) => err(StatusCode::BAD_REQUEST, e),
        Err(r) => r,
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

#[derive(Deserialize)]
struct EmbedItem {
    uid: String,
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    keywords: Vec<String>,
}

#[derive(Deserialize)]
struct EmbedRequest {
    items: Vec<EmbedItem>,
}

/// Write IPTC/XMP into folder-mode originals, in place. The UI sends small batches so it can
/// show progress; each file is verified before it is replaced (see `embed::write_file`).
async fn embed_files(State(state): State<Shared>, Json(req): Json<EmbedRequest>) -> Response {
    if req.items.len() > 100 {
        return err(StatusCode::BAD_REQUEST, "Maksimal 100 file per permintaan.");
    }
    let jobs: Vec<(String, Option<PathBuf>, embed::EmbeddedMeta)> = {
        let reg = state.registry.read().await;
        req.items
            .into_iter()
            .map(|it| {
                let path = reg.get(&it.uid).map(|e| e.path.clone());
                (it.uid, path, embed::EmbeddedMeta { title: it.title, description: it.description, keywords: it.keywords })
            })
            .collect()
    };
    let results = match blocking(move || {
        jobs.into_iter()
            .map(|(uid, path, meta)| {
                let (status, message) = match path {
                    None => ("error", "Bukan aset dari Mode Folder (file aslinya tidak diketahui). Pakai CSV.".to_string()),
                    Some(p) if !embed::can_embed(&p) => ("skipped", "Format ini tidak bisa diberi metadata; pakai CSV.".to_string()),
                    Some(p) => match embed::write_file(&p, &meta) {
                        Ok(()) => ("written", String::new()),
                        Err(e) => ("error", e),
                    },
                };
                json!({ "uid": uid, "status": status, "message": message })
            })
            .collect::<Vec<_>>()
    })
    .await
    {
        Ok(r) => r,
        Err(r) => return r,
    };
    Json(json!({ "results": results })).into_response()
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

/// Drop cached previews and registry entries for assets no longer in the workspace.
fn startup_gc(workspace: &storage::Workspace, cache: &library::Cache, registry: &mut library::Registry) {
    let doc = workspace.load();
    if doc.get("items").is_none() {
        return; // no workspace yet (fresh install / migrating from v0.3): keep everything
    }
    let keep = storage::Workspace::referenced_uids(&doc);
    let removed = cache.gc(&keep);
    registry.retain(&keep);
    let _ = registry.save();
    if removed > 0 {
        println!("  Cache: {removed} pratinjau lama dibersihkan.");
    }
}

/// Run the HTTP server until Ctrl+C (or until the process exits, in desktop mode).
async fn serve(listener: tokio::net::TcpListener, port: u16) {
    // Probe for Ghostscript off the request path (it runs `gs --version` once).
    tokio::task::spawn_blocking(ghostscript::info);
    tokio::task::spawn_blocking(ffmpeg::info);
    let config_path = config::config_path();
    let cfg = config::load(&config_path);
    let data_dir = storage::data_dir();
    if let Err(e) = std::fs::create_dir_all(&data_dir) {
        eprintln!("Gagal membuat folder data {}: {e}", data_dir.display());
    }
    let http =
        match reqwest::Client::builder().connect_timeout(Duration::from_secs(15)).timeout(Duration::from_secs(120)).user_agent(concat!("stock-metadata-studio/", env!("CARGO_PKG_VERSION"))).build() {
            Ok(c) => c,
            Err(e) => {
                eprintln!("Gagal menyiapkan HTTP client: {e}");
                return;
            }
        };
    let workspace = storage::Workspace::new(&data_dir);
    let cache = Arc::new(library::Cache::new(&data_dir));
    let mut registry = library::Registry::load(&data_dir);
    startup_gc(&workspace, &cache, &mut registry);

    let state = Arc::new(AppState {
        config: RwLock::new(cfg),
        config_path: config_path.clone(),
        http,
        ai_slots: Semaphore::new(MAX_INFLIGHT_AI),
        decode_slots: Semaphore::new(MAX_DECODES),
        port,
        workspace,
        workspace_lock: Mutex::new(()),
        registry: RwLock::new(registry),
        cache,
    });
    println!("  Pengaturan: {}", config_path.display());
    println!("  Data      : {}", data_dir.display());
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
        .route("/app.js", get(app_js))
        .route("/style.css", get(style_css))
        .route("/api/health", get(health))
        .route("/api/categories", get(categories))
        .route("/api/platforms", get(list_platforms))
        .route("/api/settings", get(get_settings).post(update_settings))
        .route("/api/settings/test", post(test_settings))
        .route("/api/models", get(list_models))
        .route("/api/workspace", get(get_workspace).put(put_workspace).layer(DefaultBodyLimit::max(WORKSPACE_LIMIT)))
        .route("/api/folder/scan", post(folder_scan))
        .route("/api/folder/pick", post(folder_pick))
        .route("/api/assets/ensure", post(assets_ensure))
        .route("/api/assets/{uid}/thumb", get(asset_thumb))
        .route("/api/assets/{uid}/raw", get(asset_raw))
        .route("/api/assets/{uid}/preview", post(asset_preview_upload))
        .route("/api/assets/{uid}/source", post(asset_source_upload).layer(DefaultBodyLimit::max(library::MAX_SOURCE_BYTES)))
        .route("/api/assets/{uid}/video", post(asset_video_upload).layer(DefaultBodyLimit::disable()))
        .route("/api/analyze", post(analyze))
        .route("/api/quality", post(quality_check).layer(DefaultBodyLimit::max(WORKSPACE_LIMIT)))
        .route("/api/export", post(export_csv).layer(DefaultBodyLimit::max(WORKSPACE_LIMIT)))
        .route("/api/embed", post(embed_files))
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
