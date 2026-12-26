//! Batch jobs against a local stand-in for each provider: request shape, polling, results, cancel.

use axum::{
    Json, Router,
    extract::{Path, State},
    http::HeaderMap,
    routing::{get, post},
};
use serde_json::{Value, json};
use sms_core::batch::{self, Item, State as JobState, Waiting};
use sms_core::config::Resolved;
use std::sync::{Arc, Mutex};

const REPLY: &str = r#"{"title":"Red apple on table","description":"d","keywords":["apple","fruit"],"category_id":7}"#;

#[derive(Default)]
struct Seen {
    body: String,
    key: String,
    cancelled: bool,
    polls: u32,
}
type Shared = Arc<Mutex<Seen>>;

fn header(h: &HeaderMap, k: &str) -> String {
    h.get(k).and_then(|v| v.to_str().ok()).unwrap_or("").to_string()
}

async fn serve(app: Router<Shared>) -> (String, Shared) {
    let seen = Shared::default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let app = app.with_state(seen.clone());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, seen)
}

fn resolved(provider: &str, model: &str, base_url: String) -> Resolved {
    Resolved { provider: provider.into(), model: model.into(), api_key: "k1".into(), base_url }
}

fn items() -> Vec<Item> {
    ["asset1", "asset2", "asset3"].iter().map(|u| serde_json::from_value(json!({ "uid": u, "filename": "a.jpg", "options": { "language": "en" } })).unwrap()).collect()
}

fn waiting() -> Vec<Waiting> {
    ["asset1", "asset2", "asset3"].iter().map(|u| serde_json::from_value(json!({ "uid": u, "has_image": true })).unwrap()).collect()
}

/// Submits, polls once while running, then checks: asset1 has metadata, asset2 an error, asset3
/// was never processed.
async fn round_trip(r: &Resolved, seen: &Shared) -> batch::Status {
    let http = reqwest::Client::new();
    let entries: Vec<String> = items().iter().map(|i| batch::entry(r, i, Some("QUJD")).unwrap()).collect();
    let id = batch::submit(&http, r, &entries).await.unwrap();
    assert_eq!(seen.lock().unwrap().key, "k1");
    let first = batch::check(&http, r, &id, &waiting()).await.unwrap();
    assert_eq!((first.state, first.done), (JobState::Running, 1));
    let last = batch::check(&http, r, &id, &waiting()).await.unwrap();
    assert_eq!(last.state, JobState::Ended);
    assert_eq!(last.results.iter().map(|x| x.uid.as_str()).collect::<Vec<_>>(), ["asset1", "asset2"]);
    let meta = last.results[0].meta.as_ref().unwrap();
    assert_eq!(meta.title, "Red apple on table");
    assert_eq!((meta.usage.input_tokens, meta.usage.output_tokens), (100, 20));
    assert!(!meta.warnings.iter().any(|w| w.contains("text only")), "{:?}", meta.warnings);
    assert!(last.results[1].error.as_ref().unwrap().contains("too big"), "{:?}", last.results[1].error);
    batch::cancel(&http, r, &id).await.unwrap();
    assert!(seen.lock().unwrap().cancelled);
    last
}

#[tokio::test]
async fn gemini() {
    let app = Router::new()
        .route(
            "/models/{call}",
            post(|State(s): State<Shared>, Path(call): Path<String>, h: HeaderMap, body: String| async move {
                assert_eq!(call, "gemini-x:batchGenerateContent");
                let mut s = s.lock().unwrap();
                (s.key, s.body) = (header(&h, "x-goog-api-key"), body);
                Json(json!({ "name": "batches/abc-1", "metadata": { "state": "BATCH_STATE_PENDING" } }))
            }),
        )
        .route(
            "/batches/{id}",
            get(|State(s): State<Shared>| async move {
                let mut s = s.lock().unwrap();
                s.polls += 1;
                if s.polls == 1 {
                    return Json(json!({ "metadata": { "state": "BATCH_STATE_RUNNING", "batchStats": { "requestCount": "3", "successfulRequestCount": "1" } } }));
                }
                Json(json!({ "done": true, "metadata": { "state": "BATCH_STATE_SUCCEEDED", "output": { "inlinedResponses": { "inlinedResponses": [
                    { "metadata": { "key": "asset1" }, "response": { "candidates": [{ "content": { "parts": [{ "text": REPLY }] } }], "usageMetadata": { "promptTokenCount": 100, "candidatesTokenCount": 15, "thoughtsTokenCount": 5 } } },
                    { "metadata": { "key": "asset2" }, "error": { "code": 3, "message": "image too big" } },
                    { "metadata": { "key": "stranger" }, "response": {} }
                ] } } } }))
            })
            .post(|State(s): State<Shared>, Path(id): Path<String>| async move {
                s.lock().unwrap().cancelled = id == "abc-1:cancel";
                Json(json!({}))
            }),
        );
    let (base, seen) = serve(app).await;
    round_trip(&resolved("gemini", "gemini-x", base), &seen).await;
    let sent: Value = serde_json::from_str(&seen.lock().unwrap().body).unwrap();
    let list = sent.pointer("/batch/inputConfig/requests/requests").unwrap().as_array().unwrap();
    assert_eq!(list.len(), 3);
    assert_eq!(list[2]["metadata"]["key"], "asset3");
    assert_eq!(list[0].pointer("/request/contents/0/parts/0/inline_data/data").unwrap(), "QUJD");
}

#[tokio::test]
async fn claude() {
    let app = Router::new()
        .route(
            "/messages/batches",
            post(|State(s): State<Shared>, h: HeaderMap, body: String| async move {
                let mut s = s.lock().unwrap();
                (s.key, s.body) = (header(&h, "x-api-key"), body);
                Json(json!({ "id": "msgbatch_01" }))
            }),
        )
        .route(
            "/messages/batches/{id}",
            get(|State(s): State<Shared>| async move {
                let mut s = s.lock().unwrap();
                s.polls += 1;
                Json(json!({ "processing_status": if s.polls == 1 { "in_progress" } else { "ended" }, "request_counts": { "succeeded": 1, "processing": 2, "errored": 0 } }))
            }),
        )
        .route(
            "/messages/batches/{id}/results",
            get(|| async {
                [
                    json!({ "custom_id": "asset1", "result": { "type": "succeeded", "message": { "stop_reason": "end_turn", "content": [{ "type": "text", "text": REPLY }], "usage": { "input_tokens": 100, "output_tokens": 20 } } } }),
                    json!({ "custom_id": "asset2", "result": { "type": "errored", "error": { "type": "error", "error": { "type": "invalid_request_error", "message": "image too big" } } } }),
                    json!({ "custom_id": "asset3", "result": { "type": "expired" } }),
                ]
                .map(|l| l.to_string())
                .join("\n")
            }),
        )
        .route("/messages/batches/{id}/cancel", post(|State(s): State<Shared>| async move { s.lock().unwrap().cancelled = true; Json(json!({})) }));
    let (base, seen) = serve(app).await;
    round_trip(&resolved("anthropic", "claude-opus-5-6", base), &seen).await;
    let sent: Value = serde_json::from_str(&seen.lock().unwrap().body).unwrap();
    assert_eq!(sent["requests"][1]["custom_id"], "asset2");
    // Not accepted in batch requests.
    assert!(sent["requests"][0]["params"].get("fallbacks").is_none());
}

#[tokio::test]
async fn openai() {
    let app = Router::new()
        .route(
            "/files",
            post(|State(s): State<Shared>, h: HeaderMap, body: String| async move {
                assert!(header(&h, "content-type").starts_with("multipart/form-data; boundary="));
                s.lock().unwrap().body = body;
                Json(json!({ "id": "file-in" }))
            }),
        )
        .route(
            "/batches",
            post(|State(s): State<Shared>, h: HeaderMap, Json(b): Json<Value>| async move {
                assert_eq!(b["input_file_id"], "file-in");
                s.lock().unwrap().key = header(&h, "authorization").replace("Bearer ", "");
                Json(json!({ "id": "batch_9" }))
            }),
        )
        .route(
            "/batches/{id}",
            get(|State(s): State<Shared>| async move {
                let mut s = s.lock().unwrap();
                s.polls += 1;
                if s.polls == 1 {
                    return Json(json!({ "status": "in_progress", "request_counts": { "completed": 1, "failed": 0, "total": 3 } }));
                }
                Json(json!({ "status": "expired", "output_file_id": "file-out", "error_file_id": "file-err" }))
            }),
        )
        .route(
            "/files/{id}/content",
            get(|Path(id): Path<String>| async move {
                if id == "file-out" {
                    json!({ "custom_id": "asset1", "response": { "status_code": 200, "body": { "choices": [{ "message": { "content": REPLY } }], "usage": { "prompt_tokens": 100, "completion_tokens": 20 } } }, "error": null }).to_string() + "\n"
                } else {
                    [
                        json!({ "custom_id": "asset2", "response": { "status_code": 400, "body": { "error": { "message": "image too big" } } }, "error": null }).to_string(),
                        json!({ "custom_id": "asset3", "response": null, "error": { "code": "batch_expired", "message": "expired" } }).to_string(),
                    ]
                    .join("\n")
                }
            }),
        )
        .route("/batches/{id}/cancel", post(|State(s): State<Shared>| async move { s.lock().unwrap().cancelled = true; Json(json!({})) }));
    let (base, seen) = serve(app).await;
    round_trip(&resolved("openai", "gpt-x", base), &seen).await;
    let body = seen.lock().unwrap().body.clone();
    let lines: Vec<Value> = body.lines().filter(|l| l.starts_with('{')).map(|l| serde_json::from_str(l).unwrap()).collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["url"], "/v1/chat/completions");
    assert!(body.contains("name=\"purpose\"\r\n\r\nbatch\r\n"));
}

#[tokio::test]
async fn refuses_what_it_cannot_send() {
    let http = reqwest::Client::new();
    let groq = resolved("groq", "m", "http://127.0.0.1:1".into());
    assert!(batch::entry(&groq, &items()[0], None).unwrap_err().message.contains("belum didukung"));
    let g = resolved("gemini", "gemini-x", "http://127.0.0.1:1".into());
    for id in ["", "batches/", "batches/../models", "abc", "batches/a?b"] {
        assert!(batch::check(&http, &g, id, &[]).await.unwrap_err().message.contains("tidak valid"), "{id}");
    }
}
