//! Batch APIs: hundreds of assets in one job at half the normal token price; the provider answers
//! within 24 hours. Gemini, OpenAI and Claude, each through its own endpoints.
//!
//! A job is built from one entry per asset (`entry`), sent (`submit`) and looked up later
//! (`check`). Nothing is kept here: the UI stores the job id with the workspace, so results can be
//! collected after a restart.

use crate::ai::{self, AiError, AiJob, ImageInput};
use crate::config::Resolved;
use crate::models::{Metadata, Options, Usage};
use crate::providers::{self, Protocol};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::HashMap;

pub const MAX_ITEMS: usize = 500;

/// Largest request body for one job. Gemini takes 20 MB inline. OpenAI (200 MB) and Claude
/// (256 MB) allow more, but an upload that large rarely survives a home connection.
pub fn max_bytes(provider: &str) -> usize {
    match providers::spec(provider).protocol {
        Protocol::Gemini => 18 * 1024 * 1024,
        _ => 40 * 1024 * 1024,
    }
}

pub fn supported(provider: &str) -> bool {
    matches!(provider, "gemini" | "openai" | "anthropic")
}

#[derive(Debug, Clone, Deserialize)]
pub struct Item {
    pub uid: String,
    #[serde(default)]
    pub filename: String,
    #[serde(default)]
    pub hint: String,
    #[serde(default)]
    pub options: Options,
}

/// An asset waiting for its result: what is needed to finish its metadata.
#[derive(Debug, Clone, Deserialize)]
pub struct Waiting {
    pub uid: String,
    #[serde(default)]
    pub has_image: bool,
    #[serde(default)]
    pub options: Options,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Running,
    /// Finished, cancelled or expired: whatever was processed is in `results`.
    Ended,
    /// The provider rejected the job as a whole.
    Failed,
}

#[derive(Debug, Serialize)]
pub struct ItemResult {
    pub uid: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub meta: Option<Metadata>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Tokens billed for a reply that could not be used.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub usage: Option<Usage>,
}

#[derive(Debug, Serialize)]
pub struct Status {
    pub state: State,
    pub done: u64,
    pub message: String,
    pub results: Vec<ItemResult>,
}

fn unsupported(provider: &str) -> AiError {
    AiError::fatal(format!("{} belum didukung untuk mode batch. Pakai Gemini, OpenAI, atau Claude.", providers::spec(provider).label))
}

/// Job ids come back from the UI and end up in a URL.
fn checked_id<'a>(r: &Resolved, id: &'a str) -> Result<&'a str, AiError> {
    let bare = if r.provider == "gemini" { id.strip_prefix("batches/").unwrap_or("") } else { id };
    let ok = !bare.is_empty() && bare.len() <= 200 && bare.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_');
    if ok { Ok(id) } else { Err(AiError::fatal("ID batch tidak valid.")) }
}

/// One asset as the provider expects it in a job, serialized.
pub fn entry(r: &Resolved, item: &Item, image_jpeg_b64: Option<&str>) -> Result<String, AiError> {
    if !supported(&r.provider) {
        return Err(unsupported(&r.provider));
    }
    if !crate::storage::valid_uid(&item.uid) {
        return Err(AiError::fatal("ID aset tidak valid."));
    }
    let job = AiJob {
        provider: &r.provider,
        base_url: &r.base_url,
        model: &r.model,
        api_key: &r.api_key,
        image: image_jpeg_b64.map(|data_b64| ImageInput { mime: "image/jpeg", data_b64 }),
        hint: &item.hint,
        filename: &item.filename,
        options: &item.options,
    };
    ai::check_ready(&job)?;
    let prompt = ai::build_prompt(&job);
    let spec = providers::spec(&r.provider);
    let v = match spec.protocol {
        Protocol::Gemini => json!({ "request": ai::gemini_body(&job, &prompt), "metadata": { "key": item.uid } }),
        Protocol::Anthropic => json!({ "custom_id": item.uid, "params": ai::anthropic_body(&job, &prompt) }),
        Protocol::OpenAi => json!({
            "custom_id": item.uid,
            "method": "POST",
            "url": "/v1/chat/completions",
            "body": ai::openai_body(&job, spec, &prompt, spec.json_mode, ai::wants_low_effort(spec.id, job.model.trim())),
        }),
    };
    Ok(v.to_string())
}

/// Uploads take longer than the client's default timeout on a slow connection.
fn patient(req: reqwest::RequestBuilder) -> reqwest::RequestBuilder {
    #[cfg(not(target_arch = "wasm32"))]
    return req.timeout(std::time::Duration::from_secs(20 * 60));
    #[cfg(target_arch = "wasm32")]
    return req;
}

fn json_post(req: reqwest::RequestBuilder, body: String) -> reqwest::RequestBuilder {
    patient(req).header("content-type", "application/json").body(body)
}

/// Send a job; returns the provider's id. Never retried: a job that did arrive would be paid twice.
pub async fn submit(http: &reqwest::Client, r: &Resolved, entries: &[String]) -> Result<String, AiError> {
    if !supported(&r.provider) {
        return Err(unsupported(&r.provider));
    }
    if entries.is_empty() || entries.len() > MAX_ITEMS {
        return Err(AiError::fatal(format!("Satu batch berisi 1–{MAX_ITEMS} aset.")));
    }
    let spec = providers::spec(&r.provider);
    let base = &r.base_url;
    let (v, id) = match spec.protocol {
        Protocol::Gemini => {
            // The entries are already JSON; joining them avoids parsing megabytes of base64 again.
            let body = format!(r#"{{"batch":{{"displayName":"stock-metadata-studio","inputConfig":{{"requests":{{"requests":[{}]}}}}}}}}"#, entries.join(","));
            let url = format!("{base}/models/{}:batchGenerateContent", r.model.trim());
            (ai::send_json(json_post(http.post(url).header("x-goog-api-key", &r.api_key), body), spec.label).await?, "/name")
        }
        Protocol::Anthropic => {
            let body = format!(r#"{{"requests":[{}]}}"#, entries.join(","));
            (ai::send_json(json_post(ai::anthropic_headers(http.post(format!("{base}/messages/batches")), &r.api_key), body), spec.label).await?, "/id")
        }
        Protocol::OpenAi => {
            // A one-file form; JSON lines never contain the boundary (newlines are escaped in JSON).
            const BOUNDARY: &str = "sms-batch-7f3c9a51";
            let form = format!(
                "--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"purpose\"\r\n\r\nbatch\r\n--{BOUNDARY}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"batch.jsonl\"\r\nContent-Type: application/jsonl\r\n\r\n{}\n\r\n--{BOUNDARY}--\r\n",
                entries.join("\n")
            );
            let upload = patient(http.post(format!("{base}/files"))).bearer_auth(&r.api_key).header("content-type", format!("multipart/form-data; boundary={BOUNDARY}")).body(form);
            let file = ai::send_json(upload, spec.label).await?;
            let Some(file_id) = file.get("id").and_then(Value::as_str) else {
                return Err(AiError::new(None, format!("{}: file batch tidak diterima.", spec.label)));
            };
            let body = json!({ "input_file_id": file_id, "endpoint": "/v1/chat/completions", "completion_window": "24h" }).to_string();
            (ai::send_json(json_post(http.post(format!("{base}/batches")).bearer_auth(&r.api_key), body), spec.label).await?, "/id")
        }
    };
    let id = v.pointer(id).and_then(Value::as_str).unwrap_or("");
    checked_id(r, id).map(str::to_string).map_err(|_| AiError::new(None, format!("{} tidak mengembalikan ID batch.", spec.label)))
}

fn job_request(http: &reqwest::Client, r: &Resolved, id: &str, cancel: bool) -> reqwest::RequestBuilder {
    let base = &r.base_url;
    let send = |url: String| if cancel { http.post(url).header("content-type", "application/json").body("{}") } else { http.get(url) };
    match providers::spec(&r.provider).protocol {
        Protocol::Gemini => send(if cancel { format!("{base}/{id}:cancel") } else { format!("{base}/{id}") }).header("x-goog-api-key", &r.api_key),
        Protocol::Anthropic => ai::anthropic_headers(send(format!("{base}/messages/batches/{id}{}", if cancel { "/cancel" } else { "" })), &r.api_key),
        Protocol::OpenAi => send(format!("{base}/batches/{id}{}", if cancel { "/cancel" } else { "" })).bearer_auth(&r.api_key),
    }
}

/// Ask the provider to stop. Assets already processed are still billed and still delivered by `check`.
pub async fn cancel(http: &reqwest::Client, r: &Resolved, id: &str) -> Result<(), AiError> {
    let id = checked_id(r, id)?;
    ai::send_ok(job_request(http, r, id, true), providers::spec(&r.provider).label).await.map(|_| ()).map_err(|e| job_error(e, providers::spec(&r.provider).label))
}

/// Counts arrive as numbers or (Google's int64) as strings.
fn number(v: &Value, ptr: &str) -> u64 {
    v.pointer(ptr).and_then(|x| x.as_u64().or_else(|| x.as_str()?.parse().ok())).unwrap_or(0)
}

/// The general 404 text blames the model name; here it is the job that is gone.
fn job_error(mut e: AiError, label: &str) -> AiError {
    if e.status == Some(404) {
        e.message = format!("batch ini tidak ditemukan di akun {label} (key diganti, atau hasilnya sudah kedaluwarsa).");
    }
    e
}

type Reply = Result<(String, Usage), AiError>;

fn error_of(v: &Value) -> AiError {
    AiError::fatal(ai::api_error_message(v, "gagal diproses penyedia"))
}

fn json_lines(text: &str) -> impl Iterator<Item = Value> + '_ {
    text.lines().filter_map(|l| serde_json::from_str(l).ok())
}

/// Where the job stands; once it has ended, also the metadata of every asset in `waiting` that the
/// provider answered. Assets it did not get to are simply absent.
pub async fn check(http: &reqwest::Client, r: &Resolved, id: &str, waiting: &[Waiting]) -> Result<Status, AiError> {
    if !supported(&r.provider) {
        return Err(unsupported(&r.provider));
    }
    let id = checked_id(r, id)?;
    let spec = providers::spec(&r.provider);
    let label = spec.label;
    let v = ai::send_json(job_request(http, r, id, false), label).await.map_err(|e| job_error(e, label))?;
    let running = |done| Ok(Status { state: State::Running, done, message: String::new(), results: Vec::new() });
    let failed = |message: String| Ok(Status { state: State::Failed, done: 0, message, results: Vec::new() });
    let mut replies: Vec<(String, Reply)> = Vec::new();
    match spec.protocol {
        Protocol::Gemini => {
            // BATCH_STATE_* in the REST answer, JOB_STATE_* in Google's own SDK types.
            let state = v.pointer("/metadata/state").and_then(Value::as_str).unwrap_or("").rsplit('_').next().unwrap_or("");
            let done = number(&v, "/metadata/batchStats/successfulRequestCount") + number(&v, "/metadata/batchStats/failedRequestCount");
            match state {
                "SUCCEEDED" | "CANCELLED" | "EXPIRED" => {}
                "FAILED" => return failed(ai::api_error_message(&v, "Gemini menolak batch ini.")),
                _ => return running(done),
            }
            let list = ["/metadata/output/inlinedResponses/inlinedResponses", "/response/inlinedResponses/inlinedResponses"].iter().find_map(|p| v.pointer(p).and_then(Value::as_array));
            for x in list.into_iter().flatten() {
                let Some(key) = x.pointer("/metadata/key").and_then(Value::as_str) else { continue };
                let reply = match x.get("response") {
                    Some(resp) => ai::gemini_reply(resp),
                    None => Err(error_of(x)),
                };
                replies.push((key.to_string(), reply));
            }
        }
        Protocol::Anthropic => {
            if v.get("processing_status").and_then(Value::as_str) != Some("ended") {
                return running(["succeeded", "errored", "canceled", "expired"].iter().map(|k| number(&v, &format!("/request_counts/{k}"))).sum());
            }
            let req = ai::anthropic_headers(patient(http.get(format!("{}/messages/batches/{id}/results", r.base_url))), &r.api_key);
            for x in json_lines(&body_text(req, label).await?) {
                let Some(key) = x.get("custom_id").and_then(Value::as_str) else { continue };
                let reply = match x.pointer("/result/type").and_then(Value::as_str) {
                    Some("succeeded") => ai::anthropic_reply(&x["result"]["message"]),
                    Some("errored") => Err(error_of(&x["result"]["error"])),
                    _ => continue, // canceled or expired: never processed, never billed
                };
                replies.push((key.to_string(), reply));
            }
        }
        Protocol::OpenAi => {
            match v.get("status").and_then(Value::as_str).unwrap_or("") {
                "completed" | "expired" | "cancelled" => {}
                "failed" => {
                    let why = v.pointer("/errors/data/0/message").and_then(Value::as_str).unwrap_or("OpenAI menolak batch ini.");
                    return failed(why.chars().take(400).collect());
                }
                _ => return running(number(&v, "/request_counts/completed") + number(&v, "/request_counts/failed")),
            }
            for file in ["output_file_id", "error_file_id"] {
                let Some(fid) = v.get(file).and_then(Value::as_str).filter(|f| !f.is_empty()) else { continue };
                let req = patient(http.get(format!("{}/files/{}/content", r.base_url, checked_id(r, fid)?))).bearer_auth(&r.api_key);
                for x in json_lines(&body_text(req, label).await?) {
                    let Some(key) = x.get("custom_id").and_then(Value::as_str) else { continue };
                    let reply = if x.pointer("/error/code").and_then(Value::as_str) == Some("batch_expired") {
                        continue; // ran out of time: not processed
                    } else if x.pointer("/response/status_code").and_then(Value::as_u64) == Some(200) {
                        ai::openai_reply(&x["response"]["body"], spec)
                    } else if x.pointer("/response/body/error").is_some() {
                        Err(error_of(&x["response"]["body"]))
                    } else {
                        Err(error_of(&x))
                    };
                    replies.push((key.to_string(), reply));
                }
            }
        }
    }
    let by_uid: HashMap<&str, &Waiting> = waiting.iter().map(|w| (w.uid.as_str(), w)).collect();
    let results: Vec<ItemResult> = replies
        .into_iter()
        .filter_map(|(uid, reply)| {
            let w = by_uid.get(uid.as_str())?;
            Some(match reply {
                Ok((text, usage)) => match ai::metadata_from(&text, usage, w.has_image, &w.options, &r.provider, &r.model) {
                    Ok(meta) => ItemResult { uid, meta: Some(meta), error: None, usage: None },
                    Err(e) => ItemResult { uid, meta: None, error: Some(e.message), usage: Some(usage) },
                },
                Err(e) => ItemResult { uid, meta: None, error: Some(e.message), usage: None },
            })
        })
        .collect();
    Ok(Status { state: State::Ended, done: results.len() as u64, message: String::new(), results })
}

async fn body_text(req: reqwest::RequestBuilder, label: &str) -> Result<String, AiError> {
    ai::send_ok(req, label).await?.text().await.map_err(|e| AiError::new(None, format!("{label}: hasil batch terputus saat diunduh ({e}).")))
}
