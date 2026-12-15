//! Vision-LLM providers. Each provider receives the same prompt + optional JPEG preview and
//! must return JSON {title, description, keywords[], category_id}. Output is always passed
//! through `models::sanitize`, so a misbehaving model cannot break platform limits.

use crate::models::{sanitize, Metadata, Options, Usage, ADOBE_CATEGORIES};
use serde::Deserialize;
use serde_json::{json, Value};
use std::time::Duration;

#[derive(Debug)]
pub struct AiError {
    pub status: Option<u16>,
    pub message: String,
    pub retryable: bool,
    pub retry_after: Option<Duration>,
}

impl AiError {
    fn new(status: Option<u16>, message: impl Into<String>) -> Self {
        let retryable = matches!(status, None | Some(408 | 429 | 500 | 502 | 503 | 504 | 529));
        Self { status, message: message.into(), retryable, retry_after: None }
    }
    fn fatal(message: impl Into<String>) -> Self {
        Self { status: None, message: message.into(), retryable: false, retry_after: None }
    }
}

pub struct ImageInput<'a> {
    /// Always "image/jpeg" from the browser, but accept png/webp as well.
    pub mime: &'a str,
    /// Base64 without the `data:` prefix.
    pub data_b64: &'a str,
}

pub struct AiJob<'a> {
    pub provider: &'a str,
    pub model: &'a str,
    pub api_key: &'a str,
    pub image: Option<ImageInput<'a>>,
    pub hint: &'a str,
    pub filename: &'a str,
    pub options: &'a Options,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
struct RawDraft {
    title: String,
    description: String,
    keywords: KeywordsField,
    category_id: Value,
}

/// Models sometimes return keywords as a comma-separated string instead of an array.
#[derive(Debug, Deserialize)]
#[serde(untagged)]
enum KeywordsField {
    List(Vec<String>),
    Text(String),
}

impl Default for KeywordsField {
    fn default() -> Self {
        KeywordsField::List(Vec::new())
    }
}

impl KeywordsField {
    fn into_vec(self) -> Vec<String> {
        match self {
            KeywordsField::List(v) => v,
            KeywordsField::Text(s) => s.split([',', ';', '\n']).map(|x| x.trim().to_string()).collect(),
        }
    }
}

fn asset_words(asset: &str) -> &'static str {
    match asset {
        "vector" => "vector illustration (EPS/AI/SVG)",
        "illustration" => "raster illustration",
        "video" => "video clip (you see a single representative frame)",
        "3d" => "3D render",
        _ => "photograph",
    }
}

pub fn build_prompt(job: &AiJob<'_>) -> String {
    let o = job.options;
    let lang = if o.is_id() {
        "Bahasa Indonesia (title, description and keywords all in Indonesian)"
    } else {
        "English (US)"
    };
    let categories = ADOBE_CATEGORIES
        .iter()
        .map(|(id, en, _)| format!("{id}={en}"))
        .collect::<Vec<_>>()
        .join(", ");

    let mut context = Vec::new();
    context.push(format!("Asset type: {}.", asset_words(o.asset_type())));
    if !o.style.is_empty() && o.style != "none" {
        context.push(format!("Visual style chosen by contributor: {}.", o.style));
    }
    if !o.background.is_empty() && o.background != "none" {
        context.push(format!("Background: {}.", o.background));
    }
    if o.ai_generated {
        context.push("The asset was created with generative AI. Do NOT describe it as a real photo of real people/places; do not include camera brands.".into());
    }
    if !job.hint.trim().is_empty() {
        context.push(format!(
            "Contributor notes (trust these for facts you cannot see, e.g. location, species, event): \"{}\".",
            job.hint.trim().chars().take(500).collect::<String>()
        ));
    }
    if !job.filename.trim().is_empty() {
        context.push(format!(
            "Original filename (may be meaningless): \"{}\".",
            job.filename.trim().chars().take(120).collect::<String>()
        ));
    }
    if job.image.is_none() {
        context.push("No image is attached: work only from the notes/filename and stay conservative — do not invent details.".into());
    }

    format!(
        "You are an expert microstock metadata editor (Adobe Stock, Freepik, Vecteezy). \
Write metadata that maximises search discoverability while staying strictly accurate to what is visible.\n\n\
{context}\n\n\
Rules:\n\
- Language: {lang}.\n\
- title: one natural descriptive phrase, {title_max} characters max, no trailing period, no keyword stuffing, \
no words like \"stock\", \"image\", \"photo of\", no brand names, no artist names, no quotes.\n\
- description: one sentence, max 200 characters, describing subject, action, setting, and mood.\n\
- keywords: exactly {kw} unique keywords (single words or short phrases of up to 3 words), lowercase, \
ordered by importance — the first 10 must be the most important (main subject, action, setting). \
Then add concepts, mood, colors, composition and use-cases. No duplicates or simple plural variants, \
no trademarks/brands/logos, no artist names, no camera/technical terms, no unrelated trending terms.\n\
- category_id: one Adobe Stock category number from: {categories}.\n\n\
Respond with JSON only, exactly this shape: \
{{\"title\": string, \"description\": string, \"keywords\": [string], \"category_id\": integer}}",
        context = context.join("\n"),
        title_max = o.title_max(),
        kw = o.keyword_target(),
    )
}

fn output_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "title": { "type": "string" },
            "description": { "type": "string" },
            "keywords": { "type": "array", "items": { "type": "string" } },
            "category_id": { "type": "integer" }
        },
        "required": ["title", "description", "keywords", "category_id"],
        "additionalProperties": false
    })
}

/// Extract the JSON object from model text: strips ```json fences and surrounding prose.
pub fn parse_draft(text: &str) -> Result<(String, String, Vec<String>, u8), AiError> {
    let start = text.find('{');
    let end = text.rfind('}');
    let slice = match (start, end) {
        (Some(s), Some(e)) if e > s => &text[s..=e],
        _ => return Err(AiError::new(None, "Respons AI tidak berisi JSON.")),
    };
    let draft: RawDraft = serde_json::from_str(slice)
        .map_err(|e| AiError::new(None, format!("JSON dari AI tidak valid: {e}")))?;
    let category = match &draft.category_id {
        Value::Number(n) => n.as_u64().unwrap_or(8) as u8,
        Value::String(s) => s.trim().parse::<u8>().unwrap_or(8),
        _ => 8,
    };
    if draft.title.trim().is_empty() {
        return Err(AiError::new(None, "AI tidak mengembalikan judul."));
    }
    Ok((draft.title, draft.description, draft.keywords.into_vec(), category))
}

fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    headers
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.trim().parse::<f64>().ok())
        .map(|s| Duration::from_secs_f64(s.clamp(0.5, 30.0)))
}

fn api_error_message(body: &Value, fallback: &str) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| body.pointer("/error").and_then(Value::as_str))
        .or_else(|| body.pointer("/message").and_then(Value::as_str))
        .unwrap_or(fallback)
        .chars()
        .take(400)
        .collect()
}

async fn send_json(req: reqwest::RequestBuilder, provider_label: &str) -> Result<Value, AiError> {
    let resp = req.send().await.map_err(|e| {
        let msg = if e.is_timeout() {
            format!("{provider_label}: waktu habis menunggu respons.")
        } else if e.is_connect() {
            format!("{provider_label}: tidak dapat terhubung. Periksa koneksi internet / proxy.")
        } else {
            format!("{provider_label}: gagal mengirim permintaan ({e}).")
        };
        AiError::new(None, msg)
    })?;
    let status = resp.status();
    let wait = retry_after(resp.headers());
    let body: Value = resp.json().await.unwrap_or(Value::Null);
    if !status.is_success() {
        let detail = api_error_message(&body, status.canonical_reason().unwrap_or("error"));
        let hint = match status.as_u16() {
            400 if detail.to_lowercase().contains("api key") => " (API key tidak valid)",
            401 | 403 => " (API key salah atau tidak punya akses ke model ini)",
            404 => " (nama model tidak ditemukan — periksa di Pengaturan)",
            429 => " (kena rate limit / kuota habis)",
            _ => "",
        };
        let mut err = AiError::new(Some(status.as_u16()), format!("{provider_label} {}: {detail}{hint}", status.as_u16()));
        err.retry_after = wait;
        return Err(err);
    }
    Ok(body)
}

/// Base URL per provider, overridable via env (testing, proxies, OpenAI-compatible servers
/// such as OpenRouter / LM Studio / Ollama for `SMS_OPENAI_BASE_URL`).
fn base_url(provider: &str) -> String {
    let (var, default) = match provider {
        "openai" => ("SMS_OPENAI_BASE_URL", "https://api.openai.com/v1"),
        "anthropic" => ("SMS_ANTHROPIC_BASE_URL", "https://api.anthropic.com/v1"),
        _ => ("SMS_GEMINI_BASE_URL", "https://generativelanguage.googleapis.com/v1beta"),
    };
    std::env::var(var).ok().filter(|v| !v.trim().is_empty()).unwrap_or_else(|| default.to_string()).trim_end_matches('/').to_string()
}

/// Read a u64 at a JSON pointer, 0 if absent.
fn tokens(v: &Value, ptr: &str) -> u64 {
    v.pointer(ptr).and_then(Value::as_u64).unwrap_or(0)
}

async fn call_gemini(client: &reqwest::Client, job: &AiJob<'_>, prompt: &str) -> Result<(String, Usage), AiError> {
    let mut parts = Vec::new();
    if let Some(img) = &job.image {
        parts.push(json!({ "inline_data": { "mime_type": img.mime, "data": img.data_b64 } }));
    }
    parts.push(json!({ "text": prompt }));
    let body = json!({
        "contents": [{ "role": "user", "parts": parts }],
        // Gemini 3+/4 docs advise keeping the default temperature; lowering it can cause loops.
        "generationConfig": { "responseMimeType": "application/json" }
    });
    let url = format!(
        "{}/models/{}:generateContent",
        base_url("gemini"),
        job.model.trim()
    );
    let v = send_json(client.post(url).header("x-goog-api-key", job.api_key).json(&body), "Gemini").await?;
    // Thinking tokens are billed as output.
    let usage = Usage {
        input_tokens: tokens(&v, "/usageMetadata/promptTokenCount"),
        output_tokens: tokens(&v, "/usageMetadata/candidatesTokenCount") + tokens(&v, "/usageMetadata/thoughtsTokenCount"),
    };
    if let Some(reason) = v.pointer("/promptFeedback/blockReason").and_then(Value::as_str) {
        return Err(AiError::fatal(format!("Gemini menolak konten ({reason}).")));
    }
    let text: String = v
        .pointer("/candidates/0/content/parts")
        .and_then(Value::as_array)
        .map(|parts| parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect())
        .unwrap_or_default();
    if text.is_empty() {
        let reason = v.pointer("/candidates/0/finishReason").and_then(Value::as_str).unwrap_or("kosong");
        return Err(AiError::new(None, format!("Gemini tidak mengembalikan teks (finishReason: {reason}).")));
    }
    Ok((text, usage))
}

#[derive(Debug, serde::Serialize, PartialEq)]
pub struct ModelInfo {
    pub id: String,
    pub display_name: String,
}

/// True for text/vision chat models; excludes TTS, live, embedding, image-gen, transcribe, etc.
pub fn is_gemini_text_model(id: &str, methods: &[&str]) -> bool {
    const EXCLUDE: &[&str] = &["tts", "live", "embedding", "transcribe", "translate", "image", "imagen", "veo", "aqa", "audio", "computer-use", "robotics"];
    id.starts_with("gemini-")
        && methods.contains(&"generateContent")
        && !EXCLUDE.iter().any(|x| id.split(['-', '.']).any(|part| part == *x) || id.contains(&format!("-{x}")))
}

/// Model family version for sorting/filtering: "gemini-3.8-flash" → 3.8, "gemini-4-hydrogen" → 4.0.
pub fn gemini_version(id: &str) -> f32 {
    let rest = id.trim_start_matches("gemini-");
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    num.trim_end_matches('.').parse().unwrap_or(0.0)
}

/// Live list from the user's Gemini account (GET /models, paginated), newest first.
pub async fn list_gemini_models(client: &reqwest::Client, api_key: &str) -> Result<Vec<ModelInfo>, AiError> {
    if api_key.is_empty() {
        return Err(AiError::fatal("Isi API key Gemini dulu untuk mengambil daftar model."));
    }
    let mut out = Vec::new();
    let mut page_token = String::new();
    for _ in 0..10 {
        let mut req = client
            .get(format!("{}/models", base_url("gemini")))
            .header("x-goog-api-key", api_key)
            .query(&[("pageSize", "1000")]);
        if !page_token.is_empty() {
            req = req.query(&[("pageToken", page_token.as_str())]);
        }
        let v = send_json(req, "Gemini").await?;
        for m in v.get("models").and_then(Value::as_array).into_iter().flatten() {
            let id = m.get("name").and_then(Value::as_str).unwrap_or("").trim_start_matches("models/").to_string();
            let methods: Vec<&str> = m
                .get("supportedGenerationMethods")
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            if is_gemini_text_model(&id, &methods) {
                let display_name = m.get("displayName").and_then(Value::as_str).unwrap_or(&id).to_string();
                out.push(ModelInfo { id, display_name });
            }
        }
        match v.get("nextPageToken").and_then(Value::as_str) {
            Some(t) if !t.is_empty() => page_token = t.to_string(),
            _ => break,
        }
    }
    out.sort_by(|a, b| gemini_version(&b.id).total_cmp(&gemini_version(&a.id)).then(a.id.cmp(&b.id)));
    out.dedup_by(|a, b| a.id == b.id);
    Ok(out)
}

async fn call_openai(client: &reqwest::Client, job: &AiJob<'_>, prompt: &str) -> Result<(String, Usage), AiError> {
    let mut content = vec![json!({ "type": "text", "text": prompt })];
    if let Some(img) = &job.image {
        content.push(json!({
            "type": "image_url",
            "image_url": { "url": format!("data:{};base64,{}", img.mime, img.data_b64), "detail": "low" }
        }));
    }
    let body = json!({
        "model": job.model.trim(),
        "messages": [{ "role": "user", "content": content }],
        "response_format": { "type": "json_object" }
    });
    let v = send_json(
        client.post(format!("{}/chat/completions", base_url("openai"))).bearer_auth(job.api_key).json(&body),
        "OpenAI",
    )
    .await?;
    if let Some(refusal) = v.pointer("/choices/0/message/refusal").and_then(Value::as_str) {
        return Err(AiError::fatal(format!("OpenAI menolak: {refusal}")));
    }
    let usage = Usage { input_tokens: tokens(&v, "/usage/prompt_tokens"), output_tokens: tokens(&v, "/usage/completion_tokens") };
    v.pointer("/choices/0/message/content")
        .and_then(Value::as_str)
        .map(|t| (t.to_string(), usage))
        .ok_or_else(|| AiError::new(None, "OpenAI tidak mengembalikan teks."))
}

/// Models that accept server-side refusal fallbacks (`fallbacks: "default"`).
fn anthropic_supports_fallbacks(model: &str) -> bool {
    ["claude-fable-5-2", "claude-fable-5-1", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-5"].contains(&model)
}

async fn call_anthropic(client: &reqwest::Client, job: &AiJob<'_>, prompt: &str) -> Result<(String, Usage), AiError> {
    let model = job.model.trim();
    let mut content = Vec::new();
    if let Some(img) = &job.image {
        content.push(json!({
            "type": "image",
            "source": { "type": "base64", "media_type": img.mime, "data": img.data_b64 }
        }));
    }
    content.push(json!({ "type": "text", "text": prompt }));
    let mut body = json!({
        "model": model,
        "max_tokens": 4000,
        // Metadata extraction is a simple task: low effort keeps latency and cost down.
        "output_config": { "effort": "low", "format": { "type": "json_schema", "schema": output_schema() } },
        "messages": [{ "role": "user", "content": content }]
    });
    let mut req = client
        .post(format!("{}/messages", base_url("anthropic")))
        .header("x-api-key", job.api_key)
        .header("anthropic-version", "2026-10-21");
    if anthropic_supports_fallbacks(model) {
        body["fallbacks"] = json!("default");
        req = req.header("anthropic-beta", "server-side-fallback-2026-07-01");
    }
    let v = send_json(req.json(&body), "Claude").await?;
    let usage = Usage {
        input_tokens: tokens(&v, "/usage/input_tokens") + tokens(&v, "/usage/cache_read_input_tokens") + tokens(&v, "/usage/cache_creation_input_tokens"),
        output_tokens: tokens(&v, "/usage/output_tokens"),
    };
    match v.get("stop_reason").and_then(Value::as_str) {
        Some("refusal") => {
            let why = v.pointer("/stop_details/explanation").and_then(Value::as_str).unwrap_or("");
            return Err(AiError::fatal(format!("Claude menolak permintaan. {why}")));
        }
        Some("max_tokens") => return Err(AiError::new(None, "Claude: output terpotong (max_tokens).")),
        _ => {}
    }
    let text: String = v
        .get("content")
        .and_then(Value::as_array)
        .map(|blocks| {
            blocks
                .iter()
                .filter(|b| b.get("type").and_then(Value::as_str) == Some("text"))
                .filter_map(|b| b.get("text").and_then(Value::as_str))
                .collect()
        })
        .unwrap_or_default();
    if text.is_empty() {
        return Err(AiError::new(None, "Claude tidak mengembalikan teks."));
    }
    Ok((text, usage))
}

async fn call_once(client: &reqwest::Client, job: &AiJob<'_>, prompt: &str) -> Result<(String, Usage), AiError> {
    match job.provider {
        "openai" => call_openai(client, job, prompt).await,
        "anthropic" => call_anthropic(client, job, prompt).await,
        _ => call_gemini(client, job, prompt).await,
    }
}

/// Call the provider with up to 3 attempts (exponential backoff, honours Retry-After).
pub async fn generate(client: &reqwest::Client, job: &AiJob<'_>) -> Result<Metadata, AiError> {
    if job.api_key.is_empty() {
        return Err(AiError::fatal("API key belum diisi. Buka Pengaturan AI atau pilih mesin Lokal."));
    }
    if job.model.trim().is_empty() || job.model.contains(['/', '?', '#', ' ']) {
        return Err(AiError::fatal("Nama model tidak valid."));
    }
    let prompt = build_prompt(job);
    let mut attempt = 0u32;
    // Every attempt that reached the model is billed, including ones whose JSON was unusable.
    let mut spent = Usage::default();
    loop {
        attempt += 1;
        let result = match call_once(client, job, &prompt).await {
            Ok((text, usage)) => {
                spent.add(usage);
                parse_draft(&text)
            }
            Err(e) => Err(e),
        };
        match result {
            Ok((title, description, keywords, category)) => {
                let mut warnings = Vec::new();
                if job.image.is_none() {
                    warnings.push(if job.options.is_id() {
                        "AI hanya membaca teks (tanpa gambar). Periksa akurasi.".to_string()
                    } else {
                        "AI used text only (no image). Check accuracy.".to_string()
                    });
                }
                let mut meta = sanitize(&title, &description, keywords, category, job.options, job.provider, job.model, warnings);
                meta.usage = spent;
                return Ok(meta);
            }
            Err(err) if err.retryable && attempt < 3 => {
                let backoff = err.retry_after.unwrap_or(Duration::from_millis(1500 * 2u64.pow(attempt - 1)));
                tokio::time::sleep(backoff).await;
            }
            Err(err) => return Err(err),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_fenced_json_and_string_keywords() {
        let text = "Here you go:\n```json\n{\"title\":\"Red apple\",\"description\":\"d\",\"keywords\":\"apple, fruit\",\"category_id\":\"7\"}\n```";
        let (t, _, k, c) = parse_draft(text).unwrap();
        assert_eq!(t, "Red apple");
        assert_eq!(k, vec!["apple", "fruit"]);
        assert_eq!(c, 7);
    }

    #[test]
    fn gemini_model_filter_and_version() {
        let gc = ["generateContent"];
        assert!(is_gemini_text_model("gemini-3.8-flash", &gc));
        assert!(is_gemini_text_model("gemini-4-hydrogen", &gc));
        assert!(is_gemini_text_model("gemini-3.5-flash-lite", &gc));
        assert!(!is_gemini_text_model("gemini-3.8-flash-lite-tts", &gc));
        assert!(!is_gemini_text_model("gemini-4-live", &gc));
        assert!(!is_gemini_text_model("gemini-3.5-transcribe", &gc));
        assert!(!is_gemini_text_model("gemini-embedding-001", &["embedContent"]));
        assert_eq!(gemini_version("gemini-3.8-flash"), 3.8);
        assert_eq!(gemini_version("gemini-4-hydrogen"), 4.0);
        assert_eq!(gemini_version("gemini-exp-1206"), 0.0);
    }

    #[test]
    fn rejects_non_json() {
        assert!(parse_draft("sorry, I can't").is_err());
    }

    #[test]
    fn prompt_mentions_limits_and_language() {
        let o = Options { language: "id".into(), keyword_target: 30, title_max: 80, ..Default::default() };
        let job = AiJob { provider: "gemini", model: "m", api_key: "k", image: None, hint: "Pantai Kuta, Bali", filename: "x.jpg", options: &o };
        let p = build_prompt(&job);
        assert!(p.contains("exactly 30 unique keywords"));
        assert!(p.contains("80 characters"));
        assert!(p.contains("Bahasa Indonesia"));
        assert!(p.contains("Pantai Kuta, Bali"));
        assert!(p.contains("No image is attached"));
    }
}
