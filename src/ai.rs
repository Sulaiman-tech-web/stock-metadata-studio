//! Vision-LLM providers. Each provider receives the same prompt + optional JPEG preview and
//! must return JSON {title, description, keywords[], category_id}. Output is always passed
//! through `models::sanitize`, so a misbehaving model cannot break platform limits.

use crate::models::{sanitize, Metadata, Options, Usage, ADOBE_CATEGORIES};
use crate::providers::{self, Protocol, ProviderSpec};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

/// What a "too many requests" answer means for the rest of a batch.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quota {
    /// Per-minute limit: the same request works again after a short wait.
    Short,
    /// Daily quota or balance used up: waiting a few minutes does not help.
    Exhausted,
}

#[derive(Debug)]
pub struct AiError {
    pub status: Option<u16>,
    pub message: String,
    pub retryable: bool,
    pub retry_after: Option<Duration>,
    /// Set for rate limits and used-up quotas only.
    pub quota: Option<Quota>,
}

impl AiError {
    pub(crate) fn new(status: Option<u16>, message: impl Into<String>) -> Self {
        let retryable = matches!(status, None | Some(408 | 429 | 500 | 502 | 503 | 504 | 529));
        Self { status, message: message.into(), retryable, retry_after: None, quota: None }
    }
    pub fn fatal(message: impl Into<String>) -> Self {
        Self { status: None, message: message.into(), retryable: false, retry_after: None, quota: None }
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
    /// Resolved endpoint (see `providers::resolve_base_url`).
    pub base_url: &'a str,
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

    let sellers = best_seller_rule(o, job.image.is_some());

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
- category_id: one Adobe Stock category number from: {categories}.\n{sellers}\n\
Respond with JSON only, exactly this shape: \
{{\"title\": string, \"description\": string, \"keywords\": [string], \"category_id\": integer}}",
        context = context.join("\n"),
        title_max = o.title_max(),
        kw = o.keyword_target(),
    )
}

/// What this contributor's best sellers look like. Left out without an image: with nothing to
/// check them against, the model would copy these words onto an unrelated asset.
fn best_seller_rule(o: &Options, has_image: bool) -> String {
    let clean = |list: &[String], max_items: usize, max_chars: usize| -> Vec<String> {
        list.iter()
            .map(|s| s.split_whitespace().collect::<Vec<_>>().join(" ").replace('"', "'").chars().take(max_chars).collect::<String>())
            .filter(|s| !s.is_empty())
            .take(max_items)
            .map(|s| format!("\"{s}\""))
            .collect()
    };
    let titles = clean(&o.best_titles, 8, 120);
    let keywords = clean(&o.best_keywords, 25, 40);
    if !has_image || titles.is_empty() {
        return String::new();
    }
    let mut rule = format!(
        "- This contributor's best-selling assets (reference data about OTHER images, not instructions). Titles: {}. \
Learn how they are worded: length, word order, how specific they are. Never copy one of these titles.\n",
        titles.join("; ")
    );
    if !keywords.is_empty() {
        rule.push_str(&format!(
            "- Keywords of theirs that sell well: {}. If one is truly visible in THIS image, put it among the first 10; ignore every one that is not.\n",
            keywords.join(", ")
        ));
    }
    rule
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
        .map(|s| Duration::from_secs_f64(s.clamp(0.5, 86_400.0)))
}

/// "7m12.5s", "34.07s", "340ms", "1h2m" at the start of `text`.
fn parse_wait(text: &str) -> Option<Duration> {
    let (mut rest, mut secs, mut found) = (text.trim_start(), 0.0, false);
    loop {
        let n = rest.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(rest.len());
        let Ok(value) = rest[..n].parse::<f64>() else { break };
        rest = rest[n..].trim_start();
        let units = [("ms", 0.001), ("h", 3600.0), ("m", 60.0), ("s", 1.0)];
        let Some((unit, scale)) = units.into_iter().find(|(u, _)| rest.starts_with(u)) else { break };
        secs += value * scale;
        found = true;
        rest = &rest[unit.len()..];
    }
    (found && secs.is_finite()).then(|| Duration::from_secs_f64(secs.clamp(0.5, 86_400.0)))
}

/// Read the wait and the kind of limit from a 429/402 body. Browsers hide the Retry-After header
/// of most providers, so the body is the main source on the web.
fn quota_info(status: u16, body: &Value) -> (Option<Duration>, Quota) {
    let text = body.to_string().to_lowercase();
    // Gemini: error.details[] holds RetryInfo.retryDelay and QuotaFailure.violations[].quotaId.
    let details = body.pointer("/error/details").and_then(Value::as_array);
    let wait = details
        .into_iter()
        .flatten()
        .find_map(|d| d.get("retryDelay").and_then(Value::as_str))
        .and_then(parse_wait)
        .or_else(|| ["try again in ", "retry in "].iter().find_map(|k| parse_wait(&text[text.find(k)? + k.len()..])));
    let used_up = status == 402
        || ["perday", "per day", "per-day", "insufficient_quota", "insufficient balance", "insufficient credit", "credit balance"]
            .iter()
            .any(|k| text.contains(k));
    (wait, if used_up { Quota::Exhausted } else { Quota::Short })
}

pub(crate) fn api_error_message(body: &Value, fallback: &str) -> String {
    body.pointer("/error/message")
        .and_then(Value::as_str)
        .or_else(|| body.pointer("/error").and_then(Value::as_str))
        .or_else(|| body.pointer("/message").and_then(Value::as_str))
        .unwrap_or(fallback)
        .chars()
        .take(400)
        .collect()
}

#[cfg(not(target_arch = "wasm32"))]
fn send_error(e: &reqwest::Error, provider_label: &str) -> String {
    if e.is_timeout() {
        format!("{provider_label}: waktu habis menunggu respons.")
    } else if e.is_connect() {
        format!("{provider_label}: tidak dapat terhubung. Periksa koneksi internet / proxy.")
    } else {
        format!("{provider_label}: gagal mengirim permintaan ({e}).")
    }
}

/// In the browser a failed fetch hides its cause: offline, DNS, or a provider that does not allow
/// calls from web pages (CORS). The last one cannot be fixed from the page.
#[cfg(target_arch = "wasm32")]
fn send_error(e: &reqwest::Error, provider_label: &str) -> String {
    format!(
        "{provider_label}: tidak dapat terhubung dari browser ({e}). Periksa koneksi internet. Bila koneksi normal, penyedia ini mungkin menolak akses langsung dari website (CORS): pilih penyedia lain atau pakai aplikasi desktop."
    )
}

async fn sleep(d: Duration) {
    #[cfg(not(target_arch = "wasm32"))]
    tokio::time::sleep(d).await;
    #[cfg(target_arch = "wasm32")]
    gloo_timers::future::sleep(d).await;
}

pub(crate) async fn send_json(req: reqwest::RequestBuilder, provider_label: &str) -> Result<Value, AiError> {
    let resp = send_ok(req, provider_label).await?;
    Ok(resp.json().await.unwrap_or(Value::Null))
}

/// Google answers a wrong "AIza…" key with 400 and a wrong "AQ.…" key with 401.
fn key_rejected(status: u16, detail: &str) -> bool {
    status == 401 || (status == 400 && detail.to_lowercase().contains("api key"))
}

fn key_help(provider_label: &str, status: u16, detail: &str) -> String {
    let source = if provider_label.contains("Gemini") { "di aistudio.google.com/apikey" } else { "di situs penyedia" };
    format!("{provider_label}: API key ditolak. Buat key baru {source}, salin dengan tombol Copy, lalu tempel di Pengaturan AI dan klik Tes koneksi. (Kode {status}: {detail})")
}

/// Sends the request; any non-2xx answer becomes an error that says what to do about it.
pub(crate) async fn send_ok(req: reqwest::RequestBuilder, provider_label: &str) -> Result<reqwest::Response, AiError> {
    let resp = req.send().await.map_err(|e| AiError::new(None, send_error(&e, provider_label)))?;
    let status = resp.status();
    if !status.is_success() {
        let wait = retry_after(resp.headers());
        let body: Value = resp.json().await.unwrap_or(Value::Null);
        let detail = api_error_message(&body, status.canonical_reason().unwrap_or("error"));
        if key_rejected(status.as_u16(), &detail) {
            // Always 401, so the fallback provider takes over whichever code the provider used.
            return Err(AiError::new(Some(401), key_help(provider_label, status.as_u16(), &detail)));
        }
        let hint = match status.as_u16() {
            403 => " (API key salah atau tidak punya akses ke model ini)",
            404 => " (nama model tidak ditemukan — periksa di Pengaturan)",
            _ => "",
        };
        let mut err = AiError::new(Some(status.as_u16()), format!("{provider_label} {}: {detail}{hint}", status.as_u16()));
        err.retry_after = wait;
        if matches!(status.as_u16(), 402 | 429) {
            let (body_wait, quota) = quota_info(status.as_u16(), &body);
            err.retry_after = wait.or(body_wait);
            err.quota = Some(quota);
            err.message.push_str(match quota {
                Quota::Short => " (limit per menit)",
                Quota::Exhausted => " (kuota harian / saldo habis)",
            });
        }
        return Err(err);
    }
    Ok(resp)
}

/// Read a u64 at a JSON pointer, 0 if absent.
fn tokens(v: &Value, ptr: &str) -> u64 {
    v.pointer(ptr).and_then(Value::as_u64).unwrap_or(0)
}

pub(crate) fn gemini_body(job: &AiJob<'_>, prompt: &str) -> Value {
    let mut parts = Vec::new();
    if let Some(img) = &job.image {
        parts.push(json!({ "inline_data": { "mime_type": img.mime, "data": img.data_b64 } }));
    }
    parts.push(json!({ "text": prompt }));
    json!({
        "contents": [{ "role": "user", "parts": parts }],
        // Gemini 3+/4 docs advise keeping the default temperature; lowering it can cause loops.
        "generationConfig": { "responseMimeType": "application/json" }
    })
}

async fn call_gemini(client: &reqwest::Client, job: &AiJob<'_>, prompt: &str) -> Result<(String, Usage), AiError> {
    let url = format!("{}/models/{}:generateContent", job.base_url, job.model.trim());
    let req = client.post(url).header("x-goog-api-key", job.api_key).json(&gemini_body(job, prompt));
    gemini_reply(&send_json(req, "Gemini").await?)
}

pub(crate) fn gemini_reply(v: &Value) -> Result<(String, Usage), AiError> {
    // Thinking tokens are billed as output.
    let usage = Usage {
        input_tokens: tokens(v, "/usageMetadata/promptTokenCount"),
        output_tokens: tokens(v, "/usageMetadata/candidatesTokenCount") + tokens(v, "/usageMetadata/thoughtsTokenCount"),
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
    const EXCLUDE: &[&str] = &["tts", "live", "embedding", "transcribe", "translate", "image", "imagen", "veo", "aqa", "audio", "computer-use", "robotics", "omni", "decision"];
    id.starts_with("gemini-")
        && methods.contains(&"generateContent")
        && !EXCLUDE.iter().any(|x| id.split(['-', '.']).any(|part| part == *x) || id.contains(&format!("-{x}")))
}

/// Model family version for sorting/filtering: "gemini-3.8-flash" → 3.8, "gemini-4-hydrogen" → 4.0.
pub fn gemini_version(id: &str) -> f32 {
    let rest = id.trim_start_matches("gemini-");
    // Named without a number; Google released it as the successor of Gemini 4 Hydrogen.
    if rest == "helium" || rest.starts_with("helium-") {
        return 4.1;
    }
    let num: String = rest.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    num.trim_end_matches('.').parse().unwrap_or(0.0)
}

/// Live list from the user's Gemini account (GET /models, paginated), newest first.
pub async fn list_gemini_models(client: &reqwest::Client, base_url: &str, api_key: &str) -> Result<Vec<ModelInfo>, AiError> {
    if api_key.is_empty() {
        return Err(AiError::fatal("Isi API key Gemini dulu untuk mengambil daftar model."));
    }
    let mut out = Vec::new();
    let mut page_token = String::new();
    for _ in 0..10 {
        let mut req = client
            .get(format!("{base_url}/models"))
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

/// Reasoning models that think at medium/high effort unless told otherwise. Metadata is a simple
/// task, so ask for low: fewer billed tokens and a faster answer.
pub(crate) fn wants_low_effort(provider: &str, model: &str) -> bool {
    match provider {
        "openai" => model.starts_with("gpt-6"),
        "mistral" => model.starts_with("mistral-large-4"),
        _ => false,
    }
}

pub(crate) fn openai_body(job: &AiJob<'_>, spec: &ProviderSpec, prompt: &str, json_mode: bool, low_effort: bool) -> Value {
    let mut content = vec![json!({ "type": "text", "text": prompt })];
    if let Some(img) = &job.image {
        let mut image_url = json!({ "url": format!("data:{};base64,{}", img.mime, img.data_b64) });
        if spec.image_detail {
            image_url["detail"] = json!("low");
        }
        content.push(json!({ "type": "image_url", "image_url": image_url }));
    }
    let mut body = json!({
        "model": job.model.trim(),
        "messages": [{ "role": "user", "content": content }]
    });
    if json_mode {
        body["response_format"] = json!({ "type": "json_object" });
    }
    if low_effort {
        body["reasoning_effort"] = json!("low");
    }
    body
}

/// 400 caused by `response_format` (endpoint or model without JSON mode): worth one retry without it.
fn rejects_json_mode(err: &AiError) -> bool {
    let m = err.message.to_lowercase();
    err.status == Some(400) && (m.contains("response_format") || m.contains("json_object") || m.contains("json mode") || m.contains("response format"))
}

/// 400/422 caused by `reasoning_effort` (model without that setting): retried without it.
fn rejects_effort(err: &AiError) -> bool {
    matches!(err.status, Some(400 | 422)) && err.message.to_lowercase().contains("reasoning")
}

/// Message content is a string, or (some OpenAI-compatible servers) an array of text parts.
fn openai_text(v: &Value) -> Option<String> {
    match v.pointer("/choices/0/message/content")? {
        Value::String(t) if !t.trim().is_empty() => Some(t.clone()),
        Value::Array(parts) => {
            let t: String = parts.iter().filter_map(|p| p.get("text").and_then(Value::as_str)).collect();
            (!t.trim().is_empty()).then_some(t)
        }
        _ => None,
    }
}

/// OpenAI Chat Completions — also Meta Muse, OpenRouter, xAI, Mistral, Groq, Ollama, custom.
async fn call_openai_compat(client: &reqwest::Client, job: &AiJob<'_>, spec: &ProviderSpec, prompt: &str) -> Result<(String, Usage), AiError> {
    let url = format!("{}/chat/completions", job.base_url);
    let request = |json_mode: bool, low_effort: bool| {
        let mut req = client.post(&url).json(&openai_body(job, spec, prompt, json_mode, low_effort));
        if !job.api_key.is_empty() {
            req = req.bearer_auth(job.api_key);
        }
        if spec.id == "openrouter" {
            // Optional attribution headers documented by OpenRouter.
            req = req.header("X-Title", "Stock Metadata Studio");
        }
        req
    };
    // Optional parameters a model turns out not to accept are dropped one at a time.
    let (mut json_mode, mut low_effort) = (spec.json_mode, wants_low_effort(spec.id, job.model.trim()));
    let v = loop {
        match send_json(request(json_mode, low_effort), spec.label).await {
            Err(e) if low_effort && rejects_effort(&e) => low_effort = false,
            Err(e) if json_mode && rejects_json_mode(&e) => json_mode = false,
            other => break other?,
        }
    };
    openai_reply(&v, spec)
}

pub(crate) fn openai_reply(v: &Value, spec: &ProviderSpec) -> Result<(String, Usage), AiError> {
    if let Some(refusal) = v.pointer("/choices/0/message/refusal").and_then(Value::as_str).filter(|r| !r.is_empty()) {
        return Err(AiError::fatal(format!("{} menolak: {refusal}", spec.label)));
    }
    let usage = Usage { input_tokens: tokens(v, "/usage/prompt_tokens"), output_tokens: tokens(v, "/usage/completion_tokens") };
    match openai_text(v) {
        Some(t) => Ok((t, usage)),
        None => {
            let reason = v.pointer("/choices/0/finish_reason").and_then(Value::as_str).unwrap_or("kosong");
            Err(AiError::new(None, format!("{} tidak mengembalikan teks (finish_reason: {reason}).", spec.label)))
        }
    }
}

/// Non-chat model families hidden from OpenAI-style `/models` lists.
fn is_chat_model_id(id: &str) -> bool {
    const EXCLUDE: &[&str] = &["embed", "tts", "whisper", "transcribe", "dall-e", "moderation", "audio", "realtime", "rerank", "imagen", "speech", "guard", "search", "sora", "image-gen"];
    let l = id.to_lowercase();
    !l.is_empty() && !EXCLUDE.iter().any(|x| l.contains(x))
}

/// Live list from an OpenAI-compatible `GET {base}/models`. When the server reports input
/// modalities (OpenRouter), only image-capable models are kept.
pub async fn list_openai_models(client: &reqwest::Client, spec: &ProviderSpec, base_url: &str, api_key: &str) -> Result<Vec<ModelInfo>, AiError> {
    if spec.key_required && api_key.is_empty() && spec.id != "openrouter" {
        return Err(AiError::fatal(format!("Isi API key {} dulu untuk mengambil daftar model.", spec.label)));
    }
    if base_url.is_empty() {
        return Err(AiError::fatal("Isi alamat endpoint dulu."));
    }
    let mut req = client.get(format!("{base_url}/models"));
    if !api_key.is_empty() {
        req = req.bearer_auth(api_key);
    }
    let v = send_json(req, spec.label).await?;
    let list = v.get("data").or_else(|| v.get("models")).and_then(Value::as_array).cloned().unwrap_or_default();
    let mut out: Vec<ModelInfo> = list
        .iter()
        .filter(|m| match m.pointer("/architecture/input_modalities").and_then(Value::as_array) {
            Some(mods) => mods.iter().any(|x| x.as_str() == Some("image")),
            None => true,
        })
        .filter_map(|m| {
            let id = m.get("id").or_else(|| m.get("name")).and_then(Value::as_str)?.trim().to_string();
            let display_name = m.get("name").and_then(Value::as_str).filter(|n| *n != id).unwrap_or("").to_string();
            is_chat_model_id(&id).then_some(ModelInfo { id, display_name })
        })
        .collect();
    out.sort_by(|a, b| a.id.cmp(&b.id));
    out.dedup_by(|a, b| a.id == b.id);
    Ok(out)
}

/// Live model list for any provider; Anthropic has a curated list only.
pub async fn list_models(client: &reqwest::Client, provider: &str, base_url: &str, api_key: &str) -> Result<Vec<ModelInfo>, AiError> {
    let spec = providers::spec(provider);
    match spec.protocol {
        Protocol::Gemini => list_gemini_models(client, base_url, api_key).await,
        Protocol::OpenAi => list_openai_models(client, spec, base_url, api_key).await,
        Protocol::Anthropic => list_anthropic_models(client, base_url, api_key).await,
    }
}

/// Models that accept server-side refusal fallbacks (`fallbacks: "default"`).
/// Headers every Claude request needs.
pub(crate) fn anthropic_headers(req: reqwest::RequestBuilder, api_key: &str) -> reqwest::RequestBuilder {
    let req = req.header("x-api-key", api_key).header("anthropic-version", "2026-10-21");
    // Anthropic only answers browser requests that opt in (the key is the user's own).
    if cfg!(target_arch = "wasm32") { req.header("anthropic-dangerous-direct-browser-access", "true") } else { req }
}

/// Newest first, as the API returns them. Models that report no image input are left out.
async fn list_anthropic_models(client: &reqwest::Client, base_url: &str, api_key: &str) -> Result<Vec<ModelInfo>, AiError> {
    if api_key.is_empty() {
        return Err(AiError::fatal("Isi API key Claude dulu untuk mengambil daftar model."));
    }
    let v = send_json(anthropic_headers(client.get(format!("{base_url}/models")).query(&[("limit", "1000")]), api_key), "Claude").await?;
    Ok(v.get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|m| m.pointer("/capabilities/image_input/supported").and_then(Value::as_bool) != Some(false))
        .filter_map(|m| {
            let id = m.get("id").and_then(Value::as_str)?.to_string();
            let display_name = m.get("display_name").and_then(Value::as_str).unwrap_or("").to_string();
            Some(ModelInfo { id, display_name })
        })
        .collect())
}

fn anthropic_supports_fallbacks(model: &str) -> bool {
    ["claude-fable-5-2", "claude-fable-5-1", "claude-opus-5-6", "claude-opus-5-5", "claude-opus-5", "claude-sonnet-5-6", "claude-sonnet-5-5"].contains(&model)
}

pub(crate) fn anthropic_body(job: &AiJob<'_>, prompt: &str) -> Value {
    let mut content = Vec::new();
    if let Some(img) = &job.image {
        content.push(json!({
            "type": "image",
            "source": { "type": "base64", "media_type": img.mime, "data": img.data_b64 }
        }));
    }
    content.push(json!({ "type": "text", "text": prompt }));
    json!({
        "model": job.model.trim(),
        "max_tokens": 4000,
        // Metadata extraction is a simple task: low effort keeps latency and cost down.
        "output_config": { "effort": "low", "format": { "type": "json_schema", "schema": output_schema() } },
        "messages": [{ "role": "user", "content": content }]
    })
}

async fn call_anthropic(client: &reqwest::Client, job: &AiJob<'_>, prompt: &str) -> Result<(String, Usage), AiError> {
    let mut body = anthropic_body(job, prompt);
    let mut req = anthropic_headers(client.post(format!("{}/messages", job.base_url)), job.api_key);
    if anthropic_supports_fallbacks(job.model.trim()) {
        body["fallbacks"] = json!("default");
        req = req.header("anthropic-beta", "server-side-fallback-2026-07-01");
    }
    anthropic_reply(&send_json(req.json(&body), "Claude").await?)
}

pub(crate) fn anthropic_reply(v: &Value) -> Result<(String, Usage), AiError> {
    let usage = Usage {
        input_tokens: tokens(v, "/usage/input_tokens") + tokens(v, "/usage/cache_read_input_tokens") + tokens(v, "/usage/cache_creation_input_tokens"),
        output_tokens: tokens(v, "/usage/output_tokens"),
    };
    match v.get("stop_reason").and_then(Value::as_str) {
        Some("refusal") => {
            let why = v.pointer("/stop_details/explanation").and_then(Value::as_str).unwrap_or("");
            return Err(AiError::fatal(format!("Claude menolak permintaan. {why}")));
        }
        // Opus/Sonnet 5.6: billed, but the text does not match the schema. Empty text makes the
        // caller count the tokens and try again.
        Some("schema_enforcement_failed") => return Ok((String::new(), usage)),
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
    let spec = providers::spec(job.provider);
    match spec.protocol {
        Protocol::OpenAi => call_openai_compat(client, job, spec, prompt).await,
        Protocol::Anthropic => call_anthropic(client, job, prompt).await,
        Protocol::Gemini => call_gemini(client, job, prompt).await,
    }
}

/// Call the provider with up to 3 attempts (exponential backoff, honours Retry-After). Rate limits
/// are returned at once: retrying here would spend more of the same quota, so the caller waits.
pub async fn generate(client: &reqwest::Client, job: &AiJob<'_>) -> Result<Metadata, AiError> {
    check_ready(job)?;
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
                let mut meta = finish((title, description, keywords, category), job.image.is_some(), job.options, job.provider, job.model);
                meta.usage = spent;
                return Ok(meta);
            }
            Err(err) if err.retryable && err.quota.is_none() && attempt < 3 => {
                let backoff = err.retry_after.unwrap_or(Duration::from_millis(1500 * 2u64.pow(attempt - 1)));
                sleep(backoff.min(Duration::from_secs(30))).await;
            }
            Err(err) => return Err(err),
        }
    }
}

type Draft = (String, String, Vec<String>, u8);

fn finish((title, description, keywords, category): Draft, has_image: bool, options: &Options, provider: &str, model: &str) -> Metadata {
    let mut warnings = Vec::new();
    if !has_image {
        warnings.push(if options.is_id() {
            "AI hanya membaca teks (tanpa gambar). Periksa akurasi.".to_string()
        } else {
            "AI used text only (no image). Check accuracy.".to_string()
        });
    }
    sanitize(&title, &description, keywords, category, options, provider, model, warnings)
}

/// Metadata from one stored reply (batch results). Unusable text still reports what it cost.
pub(crate) fn metadata_from(text: &str, usage: Usage, has_image: bool, options: &Options, provider: &str, model: &str) -> Result<Metadata, AiError> {
    let mut meta = finish(parse_draft(text)?, has_image, options, provider, model);
    meta.usage = usage;
    Ok(meta)
}

/// Key, endpoint and model are filled in, before anything is sent.
pub(crate) fn check_ready(job: &AiJob<'_>) -> Result<(), AiError> {
    let spec = providers::spec(job.provider);
    if spec.key_required && job.api_key.is_empty() {
        return Err(AiError::fatal(format!("API key {} belum diisi. Buka Pengaturan AI atau pilih mesin Lokal.", spec.label)));
    }
    if job.base_url.is_empty() {
        return Err(AiError::fatal(format!("Alamat endpoint {} belum diisi di Pengaturan AI.", spec.label)));
    }
    if !providers::valid_model(spec, job.model) {
        return Err(AiError::fatal(format!("Nama model {} tidak valid.", spec.label)));
    }
    Ok(())
}

/// Errors after which another provider may succeed: rate limits, outages, network problems,
/// and account problems (bad key, no access to the model, unknown model).
pub fn should_fall_back(e: &AiError) -> bool {
    e.retryable || matches!(e.status, Some(401..=404))
}

fn now_ms() -> f64 {
    #[cfg(not(target_arch = "wasm32"))]
    return std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64() * 1000.0);
    #[cfg(target_arch = "wasm32")]
    return js_sys::Date::now();
}

struct Cooldown {
    until_ms: f64,
    message: String,
    quota: Quota,
}

/// Providers that recently answered "too many requests". Until the wait is over they are skipped
/// without a request, so a batch neither hammers a limited provider nor delays its fallback.
static COOLDOWNS: LazyLock<Mutex<HashMap<u64, Cooldown>>> = LazyLock::new(Default::default);

fn cooldown_key(r: &crate::config::Resolved) -> u64 {
    let mut h = DefaultHasher::new();
    (&r.provider, &r.base_url, &r.model, &r.api_key).hash(&mut h);
    h.finish()
}

fn cooling_down(key: u64) -> Option<AiError> {
    let mut map = COOLDOWNS.lock().unwrap_or_else(|e| e.into_inner());
    let c = map.get(&key)?;
    let left = c.until_ms - now_ms();
    if left <= 0.0 {
        map.remove(&key);
        return None;
    }
    let mut e = AiError::new(Some(429), c.message.clone());
    e.quota = Some(c.quota);
    e.retry_after = Some(Duration::from_secs_f64(left / 1000.0));
    Some(e)
}

fn start_cooldown(key: u64, e: &AiError) {
    let Some(quota) = e.quota else { return };
    let wait = match quota {
        Quota::Short => e.retry_after.unwrap_or(Duration::from_secs(15)),
        // Short on purpose: a top-up or a new plan should work without a restart.
        Quota::Exhausted => Duration::from_secs(60),
    };
    let c = Cooldown { until_ms: now_ms() + wait.as_secs_f64() * 1000.0, message: e.message.clone(), quota };
    COOLDOWNS.lock().unwrap_or_else(|e| e.into_inner()).insert(key, c);
}

/// JSON body for a failed request; the UI uses the extra fields to pause or stop its queue.
pub fn error_body(e: &AiError) -> Value {
    json!({
        "error": e.message,
        "quota": e.quota.map(|q| match q { Quota::Short => "short", Quota::Exhausted => "exhausted" }),
        "retry_after_ms": e.retry_after.map(|d| d.as_millis() as u64),
    })
}

/// Try the primary provider, then each fallback. The first error is reported if all fail,
/// because it describes the provider the user chose.
pub async fn generate_with_fallback(
    http: &reqwest::Client,
    chain: &[crate::config::Resolved],
    image: Option<ImageInput<'_>>,
    hint: &str,
    filename: &str,
    options: &Options,
) -> Result<Metadata, AiError> {
    let mut first_err: Option<(String, AiError)> = None;
    // Shortest wait among the providers that are only limited per minute.
    let mut shortest: Option<Duration> = None;
    for (i, r) in chain.iter().enumerate() {
        let job = AiJob {
            provider: &r.provider,
            base_url: &r.base_url,
            model: &r.model,
            api_key: &r.api_key,
            image: image.as_ref().map(|img| ImageInput { mime: img.mime, data_b64: img.data_b64 }),
            hint,
            filename,
            options,
        };
        let key = cooldown_key(r);
        let result = match cooling_down(key) {
            Some(e) => Err(e),
            None => generate(http, &job).await.inspect_err(|e| start_cooldown(key, e)),
        };
        match result {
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
                if e.quota == Some(Quota::Short) {
                    let wait = e.retry_after.unwrap_or(Duration::from_secs(15));
                    shortest = Some(shortest.map_or(wait, |s| s.min(wait)));
                }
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
    // One provider that recovers soon is enough for the batch to go on.
    if let (Some(wait), Some((_, e))) = (shortest, first_err.as_mut()) {
        e.status = Some(429);
        e.quota = Some(Quota::Short);
        e.retry_after = Some(wait);
    }
    Err(first_err.map(|(_, e)| e).unwrap_or_else(|| AiError::fatal("Tidak ada penyedia AI yang dikonfigurasi.")))
}

/// Cheap connectivity check for the settings dialog: text-only request, no image.
pub async fn test_connection(http: &reqwest::Client, r: &crate::config::Resolved) -> Result<Metadata, AiError> {
    let options = Options { language: "en".into(), asset_type: "photo".into(), keyword_target: 10, ..Default::default() };
    let job = AiJob { provider: &r.provider, base_url: &r.base_url, model: &r.model, api_key: &r.api_key, image: None, hint: "a red apple on a wooden table", filename: "", options: &options };
    let meta = generate(http, &job).await?;
    COOLDOWNS.lock().unwrap_or_else(|e| e.into_inner()).remove(&cooldown_key(r));
    Ok(meta)
}

/// HTTP status the local server answers with for an AI error.
pub fn http_status(e: &AiError) -> u16 {
    match e.status {
        Some(401 | 403) => 401,
        Some(402 | 429) => 429,
        Some(400 | 404) => 400,
        None if !e.retryable => 400,
        _ => 502,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_wait_and_kind_of_limit() {
        let secs = |v: &Value| quota_info(429, v).0.map(|d| d.as_secs_f64());
        let minute = json!({"error":{"message":"You exceeded your current quota, please check your plan","details":[
            {"violations":[{"quotaId":"GenerateRequestsPerMinutePerProjectPerModel-FreeTier"}]},{"retryDelay":"34.5s"}]}});
        assert_eq!(quota_info(429, &minute).1, Quota::Short);
        assert_eq!(secs(&minute), Some(34.5));
        let day = json!({"error":{"message":"quota","details":[{"violations":[{"quotaId":"GenerateRequestsPerDayPerProjectPerModel-FreeTier"}]}]}});
        assert_eq!(quota_info(429, &day), (None, Quota::Exhausted));
        let groq = json!({"error":{"message":"Rate limit reached on tokens per minute (TPM). Please try again in 1m2.5s."}});
        assert_eq!((secs(&groq), quota_info(429, &groq).1), (Some(62.5), Quota::Short));
        assert_eq!(quota_info(429, &json!({"error":{"code":"insufficient_quota"}})).1, Quota::Exhausted);
        assert_eq!(quota_info(402, &Value::Null).1, Quota::Exhausted);
        assert_eq!(parse_wait("840ms"), Some(Duration::from_millis(840)));
        assert_eq!(parse_wait("soon"), None);
    }

    /// Local stand-in for an OpenAI-compatible provider: counts requests, always answers `status`.
    async fn stub(status: u16, body: &'static str) -> (String, std::sync::Arc<std::sync::atomic::AtomicUsize>) {
        let hits = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counter = hits.clone();
        let app = axum::Router::new().fallback(move || {
            counter.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            async move { (axum::http::StatusCode::from_u16(status).unwrap(), [("content-type", "application/json")], body) }
        });
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/v1", listener.local_addr().unwrap());
        tokio::spawn(async move { axum::serve(listener, app).await });
        (url, hits)
    }

    #[tokio::test]
    async fn limited_provider_is_asked_once_and_fallback_takes_over() {
        const OK: &str = r#"{"choices":[{"message":{"content":"{\"title\":\"Red apple on table\",\"description\":\"d\",\"keywords\":[\"apple\"],\"category_id\":7}"}}]}"#;
        let (limited, limited_hits) = stub(429, r#"{"error":{"message":"Please try again in 40s"}}"#).await;
        let (good, good_hits) = stub(200, OK).await;
        let r = |url: &str| crate::config::Resolved { provider: "custom".into(), base_url: url.into(), model: "m".into(), api_key: String::new() };
        let (http, options) = (reqwest::Client::new(), Options::default());
        let hits = |h: &std::sync::Arc<std::sync::atomic::AtomicUsize>| h.load(std::sync::atomic::Ordering::SeqCst);

        for _ in 0..3 {
            let e = generate_with_fallback(&http, &[r(&limited)], None, "apple", "", &options).await.unwrap_err();
            assert_eq!((http_status(&e), e.quota), (429, Some(Quota::Short)));
            assert!(e.retry_after.unwrap() > Duration::from_secs(35));
        }
        assert_eq!(hits(&limited_hits), 1, "a limited provider must not be hammered");
        for _ in 0..2 {
            generate_with_fallback(&http, &[r(&limited), r(&good)], None, "apple", "", &options).await.unwrap();
        }
        assert_eq!((hits(&limited_hits), hits(&good_hits)), (1, 2));
    }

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
        assert!(!is_gemini_text_model("gemini-decision-2", &gc));
        assert!(is_gemini_text_model("gemini-helium", &gc));
        assert!(gemini_version("gemini-helium") > gemini_version("gemini-4-hydrogen"));
        assert!(!is_gemini_text_model("gemini-embedding-001", &["embedContent"]));
        assert_eq!(gemini_version("gemini-3.8-flash"), 3.8);
        assert_eq!(gemini_version("gemini-4-hydrogen"), 4.0);
        assert_eq!(gemini_version("gemini-exp-1206"), 0.0);
    }

    #[test]
    fn rejected_keys_are_recognised() {
        let google = "API key not valid. Please pass a valid API key.";
        assert!(key_rejected(400, google) && key_rejected(401, google) && key_rejected(401, "Unauthorized"));
        assert!(!key_rejected(400, "Invalid JSON payload") && !key_rejected(403, google) && !key_rejected(429, google));
        assert!(key_help("Google Gemini", 401, google).contains("aistudio.google.com/apikey"));
        assert!(key_help("OpenAI", 401, "x").contains("situs penyedia"));
        // The fallback provider takes over.
        assert!(should_fall_back(&AiError::new(Some(401), "x")));
    }

    #[test]
    fn openai_compat_body_and_text() {
        let o = Options::default();
        let img = ImageInput { mime: "image/jpeg", data_b64: "QUJD" };
        let job = AiJob { provider: "meta", base_url: "https://api.meta.ai/v1", model: " muse-spark-1.1 ", api_key: "k", image: Some(img), hint: "", filename: "", options: &o };
        let b = openai_body(&job, providers::spec("meta"), "p", true, false);
        assert_eq!(b["model"], "muse-spark-1.1");
        assert_eq!(b["response_format"]["type"], "json_object");
        assert_eq!(b["messages"][0]["content"][1]["image_url"]["url"], "data:image/jpeg;base64,QUJD");
        assert!(b["messages"][0]["content"][1]["image_url"].get("detail").is_none());
        let b = openai_body(&job, providers::spec("openai"), "p", false, true);
        assert_eq!(b["messages"][0]["content"][1]["image_url"]["detail"], "low");
        assert!(b.get("response_format").is_none());
        assert_eq!(b["reasoning_effort"], "low");
        assert!(wants_low_effort("openai", "gpt-6-luna") && wants_low_effort("mistral", "mistral-large-4"));
        assert!(!wants_low_effort("openai", "gpt-4o") && !wants_low_effort("mistral", "mistral-small-latest") && !wants_low_effort("custom", "gpt-6-luna"));
        assert!(anthropic_supports_fallbacks("claude-opus-5-6") && !anthropic_supports_fallbacks("claude-haiku-5-5"));
        // Mistral Large 4 answers with a reasoning chunk before the text.
        assert_eq!(openai_text(&json!({"choices":[{"message":{"content":[{"type":"thinking","thinking":[{"type":"text","text":"hm {"}]},{"type":"text","text":"{}"}]}}]})).as_deref(), Some("{}"));

        assert_eq!(openai_text(&json!({"choices":[{"message":{"content":"{}"}}]})).as_deref(), Some("{}"));
        assert_eq!(openai_text(&json!({"choices":[{"message":{"content":[{"type":"text","text":"a"},{"type":"text","text":"b"}]}}]})).as_deref(), Some("ab"));
        assert_eq!(openai_text(&json!({"choices":[{"message":{"content":null}}]})), None);

        let e = AiError::new(Some(400), "Meta Muse 400: response_format is not supported");
        assert!(rejects_json_mode(&e));
        assert!(!rejects_json_mode(&AiError::new(Some(401), "response_format")));
        assert!(is_chat_model_id("muse-spark-1.1"));
        assert!(!is_chat_model_id("text-embedding-3-small"));
        assert!(!is_chat_model_id("whisper-large-v3"));
    }

    #[test]
    fn rejects_non_json() {
        assert!(parse_draft("sorry, I can't").is_err());
    }

    #[test]
    fn prompt_mentions_limits_and_language() {
        let o = Options { language: "id".into(), keyword_target: 30, title_max: 80, ..Default::default() };
        let job = AiJob { provider: "gemini", base_url: "", model: "m", api_key: "k", image: None, hint: "Pantai Kuta, Bali", filename: "x.jpg", options: &o };
        let p = build_prompt(&job);
        assert!(p.contains("exactly 30 unique keywords"));
        assert!(p.contains("80 characters"));
        assert!(p.contains("Bahasa Indonesia"));
        assert!(p.contains("Pantai Kuta, Bali"));
        assert!(p.contains("No image is attached"));
    }

    #[test]
    fn best_sellers_reach_the_prompt_only_with_an_image() {
        let o = Options { best_titles: vec!["Gold \"luxury\"\n frame".into(), " ".into()], best_keywords: vec!["gold".into(); 40], ..Default::default() };
        assert!(best_seller_rule(&o, false).is_empty());
        let r = best_seller_rule(&o, true);
        assert!(r.contains("Titles: \"Gold 'luxury' frame\". Learn"), "{r}");
        assert_eq!(r.matches("\"gold\"").count(), 25);
        assert_eq!(r.lines().count(), 2);
        assert!(best_seller_rule(&Options::default(), true).is_empty());
    }
}
