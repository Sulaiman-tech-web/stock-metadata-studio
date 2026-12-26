//! Browser bindings of the Stock Metadata Studio core.
//!
//! The web page (`webapp/web-backend.js`) answers the same `/api/*` calls as the desktop server,
//! with this module doing the work the server does there: AI requests (straight from the
//! browser to the provider, with the user's own key), the offline rule engine, quality checks,
//! CSV export, IPTC/XMP writing and previews.
//!
//! Values cross the boundary as JSON strings and byte arrays. Errors are a JSON string
//! `{"status": <http status>, "error": "<message>"}` so the page can build the same HTTP-like
//! responses the desktop server sends.

use base64::Engine as _;
use serde::Deserialize;
use serde_json::{Value, json};
use sms_core::{ai, batch, config, embed, export, imaging, local_engine, models, platforms, providers, quality, storage};
use wasm_bindgen::prelude::*;

fn fail(status: u16, message: impl Into<String>) -> JsValue {
    JsValue::from_str(&json!({ "status": status, "error": message.into() }).to_string())
}

fn parse<T: for<'de> Deserialize<'de>>(text: &str) -> Result<T, JsValue> {
    serde_json::from_str(text).map_err(|e| fail(400, format!("Permintaan tidak valid: {e}")))
}

/// Saved config from browser storage; anything unreadable starts from the defaults.
fn load_config(text: &str) -> config::Config {
    serde_json::from_str::<config::Config>(text).map(config::Config::normalized).unwrap_or_default()
}

fn http() -> reqwest::Client {
    reqwest::Client::new()
}

#[wasm_bindgen]
pub fn version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Categories and platform rules (`/api/categories`, `/api/platforms`).
#[wasm_bindgen]
pub fn catalog() -> String {
    let categories: Vec<_> = models::ADOBE_CATEGORIES.iter().map(|(id, en, idn)| json!({ "id": id, "en": en, "id_label": idn })).collect();
    json!({ "categories": categories, "platforms": platforms::PLATFORMS }).to_string()
}

/// Normalized config JSON (also migrates/repairs whatever was stored).
#[wasm_bindgen]
pub fn config_normalize(cfg: &str) -> String {
    serde_json::to_string(&load_config(cfg)).unwrap_or_default()
}

/// Settings dialog view: keys masked. Ghostscript and FFmpeg do not exist in the browser.
#[wasm_bindgen]
pub fn settings_view(cfg: &str) -> String {
    let mut v = load_config(cfg).view();
    v["ghostscript"] = Value::Null;
    v["ffmpeg"] = Value::Null;
    v["web"] = json!(true);
    v.to_string()
}

/// Apply a settings change; returns the new config JSON to store.
#[wasm_bindgen]
pub fn settings_apply(cfg: &str, update: &str) -> Result<String, JsValue> {
    let upd: config::SettingsUpdate = parse(update)?;
    let next = load_config(cfg).apply(upd).map_err(|e| fail(400, e))?;
    serde_json::to_string(&next).map_err(|e| fail(500, e.to_string()))
}

#[derive(Deserialize)]
struct AnalyzeRequest {
    #[serde(default)]
    filename: String,
    #[serde(default)]
    hint: String,
    /// "ai" | "local"
    #[serde(default)]
    engine: String,
    #[serde(default)]
    options: models::Options,
}

/// Generate metadata. `preview` is the stored 1024 px JPEG, if the asset has one.
#[wasm_bindgen]
pub async fn analyze(cfg: String, request: String, preview: Option<Vec<u8>>) -> Result<String, JsValue> {
    let req: AnalyzeRequest = parse(&request)?;
    if req.engine != "ai" {
        if req.hint.trim().is_empty() && req.filename.trim().is_empty() {
            return Err(fail(400, "Isi petunjuk atau nama file untuk mesin lokal."));
        }
        return Ok(serde_json::to_string(&local_engine::generate(&req.hint, &req.filename, &req.options)).unwrap_or_default());
    }
    let cfg = load_config(&cfg);
    let image_b64 = preview.and_then(|p| imaging::analysis_jpeg(&p, cfg.preview_px)).map(|j| base64::engine::general_purpose::STANDARD.encode(j));
    if image_b64.is_none() && req.hint.trim().is_empty() && req.filename.trim().is_empty() {
        return Err(fail(400, "Tidak ada gambar maupun petunjuk untuk dianalisis."));
    }
    let image = image_b64.as_deref().map(|data| ai::ImageInput { mime: "image/jpeg", data_b64: data });
    match ai::generate_with_fallback(&http(), &cfg.chain(), image, &req.hint, &req.filename, &req.options).await {
        Ok(meta) => Ok(serde_json::to_string(&meta).unwrap_or_default()),
        Err(e) => Err(ai_fail(&e)),
    }
}

fn ai_fail(e: &ai::AiError) -> JsValue {
    let mut body = ai::error_body(e);
    body["status"] = json!(ai::http_status(e));
    JsValue::from_str(&body.to_string())
}

/// Builds one batch job. The page adds assets one by one, so their previews never sit in memory
/// together.
#[wasm_bindgen]
pub struct BatchJob {
    r: config::Resolved,
    preview_px: u32,
    entries: Vec<String>,
    accepted: Vec<Value>,
    bytes: usize,
}

#[wasm_bindgen]
impl BatchJob {
    #[wasm_bindgen(constructor)]
    pub fn new(cfg: &str) -> BatchJob {
        let cfg = load_config(cfg);
        BatchJob { r: cfg.resolved(&cfg.provider), preview_px: cfg.preview_px, entries: Vec::new(), accepted: Vec::new(), bytes: 0 }
    }

    /// False when the job is full: send it and put this asset in the next one.
    pub fn add(&mut self, item: &str, preview: Option<Vec<u8>>) -> Result<bool, JsValue> {
        let item: batch::Item = parse(item)?;
        let image = preview.and_then(|p| imaging::analysis_jpeg(&p, self.preview_px)).map(|j| base64::engine::general_purpose::STANDARD.encode(j));
        let entry = batch::entry(&self.r, &item, image.as_deref()).map_err(|e| ai_fail(&e))?;
        if self.entries.len() >= batch::MAX_ITEMS || (!self.entries.is_empty() && self.bytes + entry.len() > batch::max_bytes(&self.r.provider)) {
            return Ok(false);
        }
        self.bytes += entry.len() + 1;
        self.entries.push(entry);
        self.accepted.push(json!({ "uid": item.uid, "has_image": image.is_some() }));
        Ok(true)
    }

    pub async fn send(self) -> Result<String, JsValue> {
        let id = batch::submit(&http(), &self.r, &self.entries).await.map_err(|e| ai_fail(&e))?;
        Ok(json!({ "id": id, "provider": self.r.provider, "model": self.r.model, "accepted": self.accepted }).to_string())
    }
}

#[derive(Deserialize)]
struct BatchRef {
    id: String,
    provider: String,
    model: String,
    #[serde(default)]
    waiting: Vec<batch::Waiting>,
}

fn batch_target(cfg: &str, b: &BatchRef) -> config::Resolved {
    let mut r = load_config(cfg).resolved(&b.provider);
    r.model = b.model.clone();
    r
}

#[wasm_bindgen]
pub async fn batch_check(cfg: String, request: String) -> Result<String, JsValue> {
    let req: BatchRef = parse(&request)?;
    let status = batch::check(&http(), &batch_target(&cfg, &req), &req.id, &req.waiting).await.map_err(|e| ai_fail(&e))?;
    Ok(serde_json::to_string(&status).unwrap_or_default())
}

#[wasm_bindgen]
pub async fn batch_cancel(cfg: String, request: String) -> Result<String, JsValue> {
    let req: BatchRef = parse(&request)?;
    batch::cancel(&http(), &batch_target(&cfg, &req), &req.id).await.map_err(|e| ai_fail(&e))?;
    Ok(json!({ "ok": true }).to_string())
}

/// Text-only request to the primary provider (settings dialog "Tes koneksi").
#[wasm_bindgen]
pub async fn test_connection(cfg: String) -> Result<String, JsValue> {
    let cfg = load_config(&cfg);
    let r = cfg.resolved(&cfg.provider);
    match ai::test_connection(&http(), &r).await {
        Ok(meta) => Ok(json!({ "ok": true, "provider": r.provider, "model": r.model, "sample_title": meta.title, "usage": meta.usage }).to_string()),
        Err(e) => Err(fail(400, e.message)),
    }
}

/// Live model list of one provider (or the primary one).
#[wasm_bindgen]
pub async fn list_models(cfg: String, provider: Option<String>) -> Result<String, JsValue> {
    let cfg = load_config(&cfg);
    let p = provider.filter(|p| providers::get(p).is_some()).unwrap_or_else(|| cfg.provider.clone());
    let r = cfg.resolved(&p);
    match ai::list_models(&http(), &r.provider, &r.base_url, &r.api_key).await {
        Ok(models) => Ok(json!({ "provider": r.provider, "models": models }).to_string()),
        Err(e) => Err(fail(400, e.message)),
    }
}

#[wasm_bindgen]
pub fn quality_check(request: &str) -> Result<String, JsValue> {
    let req: quality::QcRequest = parse(request)?;
    let res = quality::run(&req).map_err(|e| fail(400, e))?;
    serde_json::to_string(&res).map_err(|e| fail(500, e.to_string()))
}

/// CSV export: `{"filename": ..., "body": ...}`.
#[wasm_bindgen]
pub fn export_csv(request: &str) -> Result<String, JsValue> {
    let req: export::ExportRequest = parse(request)?;
    let file = export::build(&req).map_err(|e| fail(400, e))?;
    Ok(json!({ "filename": file.filename, "body": file.body }).to_string())
}

/// A stored preview built from image bytes.
#[wasm_bindgen]
pub struct Prepared {
    inner: imaging::Prepared,
    source: &'static str,
}

#[wasm_bindgen]
impl Prepared {
    #[wasm_bindgen(getter)]
    pub fn preview(&self) -> Vec<u8> {
        self.inner.preview.clone()
    }
    #[wasm_bindgen(getter)]
    pub fn thumb(&self) -> Vec<u8> {
        self.inner.thumb.clone()
    }
    #[wasm_bindgen(getter)]
    pub fn dhash(&self) -> String {
        self.inner.dhash.clone()
    }
    #[wasm_bindgen(getter)]
    pub fn width(&self) -> u32 {
        self.inner.width
    }
    #[wasm_bindgen(getter)]
    pub fn height(&self) -> u32 {
        self.inner.height
    }
    /// "image" (decoded file) or "embedded" (thumbnail inside an EPS/AI).
    #[wasm_bindgen(getter)]
    pub fn source(&self) -> String {
        self.source.to_string()
    }
}

/// Largest original decoded in the page (TIFF, EPS/AI): wasm memory is limited to 4 GB and a
/// 200 MB TIFF already needs several hundred MB while decoding.
const MAX_SOURCE_BYTES: usize = 200 * 1024 * 1024;

/// Preview, thumbnail and dHash from a raster file (a browser-made JPEG, or a TIFF/BMP the browser
/// cannot decode) or from the thumbnail embedded in an EPS/AI file.
#[wasm_bindgen]
pub fn prepare(bytes: &[u8]) -> Result<Prepared, JsValue> {
    if bytes.len() > MAX_SOURCE_BYTES {
        return Err(fail(413, "File terlalu besar untuk dibuat pratinjau di browser (maks. 200 MB)."));
    }
    let none: Option<fn() -> Result<image::DynamicImage, String>> = None;
    let (img, source) = imaging::decode_any(bytes, none).map_err(|e| fail(422, e))?;
    let inner = imaging::prepare(&img).map_err(|e| fail(500, e))?;
    Ok(Prepared { inner, source })
}

#[derive(Deserialize)]
struct EmbedMeta {
    title: String,
    #[serde(default)]
    description: String,
    #[serde(default)]
    keywords: Vec<String>,
}

/// JPEG/PNG bytes with title, description and keywords written as IPTC + XMP (verified).
#[wasm_bindgen]
pub fn embed_metadata(bytes: &[u8], meta: &str) -> Result<Vec<u8>, JsValue> {
    let m: EmbedMeta = parse(meta)?;
    embed::embed_bytes(bytes, &embed::EmbeddedMeta { title: m.title, description: m.description, keywords: m.keywords }).map_err(|e| fail(422, e))
}

/// Metadata already embedded in JPEG/PNG bytes, or `undefined`.
#[wasm_bindgen]
pub fn read_metadata(bytes: &[u8]) -> Option<String> {
    let m = embed::read_bytes(bytes)?;
    Some(json!({ "title": m.title, "description": m.description, "keywords": m.keywords }).to_string())
}

/// Stable asset id for a path inside a picked folder (same scheme as the desktop app).
#[wasm_bindgen]
pub fn uid_for(path: &str) -> String {
    format!("f{:016x}", storage::fnv1a64(path.as_bytes()))
}
