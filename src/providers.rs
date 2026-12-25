//! Registry of AI providers. Adding a provider that speaks one of the three wire protocols is a
//! one-entry change here; `ai.rs` dispatches on `Protocol`, `config.rs` and the settings API
//! iterate over `PROVIDERS`, and the UI renders whatever the server reports.

use serde::Serialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Protocol {
    /// Google `models/{model}:generateContent`.
    Gemini,
    /// Anthropic Messages API.
    Anthropic,
    /// OpenAI Chat Completions (also served by Meta Model API, OpenRouter, xAI, Mistral,
    /// Groq, Ollama, LM Studio, vLLM, ...).
    OpenAi,
}

#[derive(Debug, Serialize)]
pub struct ProviderSpec {
    pub id: &'static str,
    pub label: &'static str,
    pub protocol: Protocol,
    /// Default endpoint (without trailing slash). Empty = the user must enter one.
    pub base_url: &'static str,
    /// Environment variable that overrides `base_url`.
    #[serde(skip)]
    pub base_env: &'static str,
    /// Environment variables checked (in order) when no key is saved.
    #[serde(skip)]
    pub key_env: &'static [&'static str],
    pub default_model: &'static str,
    /// Local servers (Ollama) and custom endpoints may not need a key.
    pub key_required: bool,
    /// The endpoint is editable in the settings dialog.
    pub custom_base: bool,
    /// Ask for `response_format: json_object`. Endpoints that reject it are retried without it.
    #[serde(skip)]
    pub json_mode: bool,
    /// Send OpenAI's `image_url.detail = "low"` (only OpenAI documents it; others may reject it).
    #[serde(skip)]
    pub image_detail: bool,
    /// `GET {base}/models` returns a usable list.
    pub list_models: bool,
}

const fn openai_compat(
    id: &'static str,
    label: &'static str,
    base_url: &'static str,
    base_env: &'static str,
    key_env: &'static [&'static str],
    default_model: &'static str,
) -> ProviderSpec {
    ProviderSpec {
        id,
        label,
        protocol: Protocol::OpenAi,
        base_url,
        base_env,
        key_env,
        default_model,
        key_required: true,
        custom_base: false,
        json_mode: true,
        image_detail: false,
        list_models: true,
    }
}

pub const PROVIDERS: &[ProviderSpec] = &[
    ProviderSpec {
        id: "gemini",
        label: "Google Gemini",
        protocol: Protocol::Gemini,
        base_url: "https://generativelanguage.googleapis.com/v1beta",
        base_env: "SMS_GEMINI_BASE_URL",
        key_env: &["GEMINI_API_KEY", "GOOGLE_API_KEY"],
        // Gemini 3.8 Flash: GA, vision, stable pricing — a good default for batch metadata.
        default_model: "gemini-3.8-flash",
        key_required: true,
        custom_base: false,
        json_mode: true,
        image_detail: false,
        list_models: true,
    },
    ProviderSpec {
        image_detail: true,
        ..openai_compat("openai", "OpenAI", "https://api.openai.com/v1", "SMS_OPENAI_BASE_URL", &["OPENAI_API_KEY"], "gpt-6-luna")
    },
    ProviderSpec {
        id: "anthropic",
        label: "Anthropic Claude",
        protocol: Protocol::Anthropic,
        base_url: "https://api.anthropic.com/v1",
        base_env: "SMS_ANTHROPIC_BASE_URL",
        key_env: &["ANTHROPIC_API_KEY"],
        default_model: "claude-opus-5-6",
        key_required: true,
        custom_base: false,
        json_mode: true,
        image_detail: false,
        list_models: true,
    },
    // Meta Model API (dev.meta.ai): OpenAI-compatible Chat Completions. Public preview.
    openai_compat("meta", "Meta Muse", "https://api.meta.ai/v1", "SMS_META_BASE_URL", &["META_API_KEY", "MUSE_API_KEY"], "muse-spark-1.3"),
    openai_compat("openrouter", "OpenRouter", "https://openrouter.ai/api/v1", "SMS_OPENROUTER_BASE_URL", &["OPENROUTER_API_KEY"], "openai/gpt-6-luna"),
    openai_compat("xai", "xAI Grok", "https://api.x.ai/v1", "SMS_XAI_BASE_URL", &["XAI_API_KEY"], "grok-4.7"),
    openai_compat("mistral", "Mistral", "https://api.mistral.ai/v1", "SMS_MISTRAL_BASE_URL", &["MISTRAL_API_KEY"], "mistral-large-4"),
    openai_compat("groq", "Groq", "https://api.groq.com/openai/v1", "SMS_GROQ_BASE_URL", &["GROQ_API_KEY"], "qwen/qwen3.8-27b"),
    ProviderSpec {
        key_required: false,
        custom_base: true,
        ..openai_compat("ollama", "Ollama (lokal)", "http://localhost:11434/v1", "SMS_OLLAMA_BASE_URL", &[], "qwen3-vl")
    },
    ProviderSpec {
        key_required: false,
        custom_base: true,
        ..openai_compat("custom", "Endpoint kustom", "", "SMS_CUSTOM_BASE_URL", &["SMS_CUSTOM_API_KEY"], "")
    },
];

pub const DEFAULT_PROVIDER: &str = "gemini";

pub fn get(id: &str) -> Option<&'static ProviderSpec> {
    PROVIDERS.iter().find(|p| p.id == id)
}

/// Unknown ids fall back to the default provider so a stale config never panics.
pub fn spec(id: &str) -> &'static ProviderSpec {
    get(id).unwrap_or(&PROVIDERS[0])
}

/// A user-entered endpoint: http(s) only, no whitespace/control characters, sane length.
pub fn valid_base_url(url: &str) -> bool {
    let u = url.trim();
    (u.starts_with("https://") || u.starts_with("http://"))
        && u.len() > "http://".len()
        && u.len() <= 300
        && !u.chars().any(|c| c.is_whitespace() || c.is_control())
}

/// Endpoint actually used: saved value (editable providers only) → env override → default.
pub fn resolve_base_url(spec: &ProviderSpec, saved: &str) -> String {
    let saved = saved.trim();
    let url = if spec.custom_base && !saved.is_empty() {
        saved.to_string()
    } else {
        std::env::var(spec.base_env).ok().map(|v| v.trim().to_string()).filter(|v| !v.is_empty()).unwrap_or_else(|| spec.base_url.to_string())
    };
    url.trim_end_matches('/').to_string()
}

/// Defaults of v0.5.1 and older, moved once to today's default (see `Config::models_rev`).
/// Ollama is left out: a new default there means a download of several GB.
pub fn is_previous_default(id: &str, model: &str) -> bool {
    matches!(
        (id, model),
        ("openai", "gpt-4.1-mini")
            | ("anthropic", "claude-opus-5-5")
            | ("meta", "muse-spark-1.1")
            | ("openrouter", "openai/gpt-4.1-mini")
            | ("xai", "grok-4")
            | ("mistral", "mistral-medium-latest")
            | ("groq", "meta-llama/llama-4-scout-17b-16e-instruct")
    )
}

/// Replacement for a model its provider has shut down or is about to (checked December 2026
/// against each provider's deprecation page). Models that still work are never replaced here.
pub fn successor(id: &str, model: &str) -> Option<&'static str> {
    let m = model.trim();
    Some(match id {
        "gemini" => {
            let g = m.trim_start_matches("models/");
            if g.starts_with("gemini-1.") || g.starts_with("gemini-2.") || g == "gemini-pro" || g == "gemini-pro-vision" {
                "gemini-3.8-flash"
            } else {
                return None;
            }
        }
        // gpt-4o and gpt-4.1 stop on 2027-01-14; the others stopped in October/December 2026.
        "openai" => match m {
            "gpt-4o" | "gpt-4o-mini" | "gpt-4.1" | "gpt-4.1-mini" | "gpt-4.1-nano" | "gpt-4-turbo" | "gpt-5-nano" => "gpt-6-luna",
            "gpt-5-mini" => "gpt-6.1-terra",
            "gpt-5" => "gpt-6.2-sol",
            _ => return None,
        },
        "openrouter" => match m {
            "openai/gpt-4o" | "openai/gpt-4o-mini" | "openai/gpt-4.1" | "openai/gpt-4.1-mini" => "openai/gpt-6-luna",
            _ => return None,
        },
        "meta" => match m {
            "muse-spark-1.3-contributor" => "muse-spark-1.3",
            "muse-spark-1.2-contributor" => "muse-spark-1.2",
            _ => return None,
        },
        // xAI already answers grok-4 with grok-4.3, at grok-4.3 prices.
        "xai" if m == "grok-4" => "grok-4.3",
        "groq" if m.starts_with("meta-llama/llama-4-") || m == "qwen/qwen3.6-27b" => "qwen/qwen3.8-27b",
        _ => return None,
    })
}

/// Model ids go into a JSON body (or, for Gemini, a URL path segment).
pub fn valid_model(spec: &ProviderSpec, model: &str) -> bool {
    let m = model.trim();
    if m.is_empty() || m.len() > 200 || m.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return false;
    }
    match spec.protocol {
        // Path segment: no separators or query characters.
        Protocol::Gemini => !m.contains(['/', '?', '#', '%']),
        // OpenRouter/Groq ids contain '/', e.g. "qwen/qwen3.8-27b".
        _ => true,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_ids_are_unique_and_complete() {
        let mut ids: Vec<_> = PROVIDERS.iter().map(|p| p.id).collect();
        ids.sort();
        ids.dedup();
        assert_eq!(ids.len(), PROVIDERS.len());
        assert_eq!(PROVIDERS[0].id, DEFAULT_PROVIDER);
        for p in PROVIDERS {
            assert!(p.custom_base || !p.base_url.is_empty(), "{} needs an endpoint", p.id);
            assert!(p.base_url.is_empty() || valid_base_url(p.base_url), "{} default endpoint invalid", p.id);
        }
        assert_eq!(spec("meta").protocol, Protocol::OpenAi);
        assert_eq!(spec("nope").id, "gemini");
    }

    #[test]
    fn base_url_rules() {
        assert!(valid_base_url("http://localhost:1234/v1"));
        assert!(valid_base_url("https://api.example.com/v1"));
        assert!(!valid_base_url("ftp://x"));
        assert!(!valid_base_url("http://"));
        assert!(!valid_base_url("https://a b"));
        assert!(!valid_base_url("javascript:alert(1)"));
        // Saved endpoint is ignored for non-editable providers.
        assert_eq!(resolve_base_url(spec("meta"), "https://evil.example"), "https://api.meta.ai/v1");
        assert_eq!(resolve_base_url(spec("ollama"), "http://127.0.0.1:11434/v1/"), "http://127.0.0.1:11434/v1");
    }

    #[test]
    fn replacements_are_never_retired_themselves() {
        for p in PROVIDERS {
            assert_eq!(successor(p.id, p.default_model), None, "{}", p.id);
            assert!(!is_previous_default(p.id, p.default_model), "{}", p.id);
        }
        assert_eq!(successor("openai", "gpt-4o"), Some("gpt-6-luna"));
        assert_eq!(successor("groq", "meta-llama/llama-4-maverick-17b-128e-instruct"), Some("qwen/qwen3.8-27b"));
        assert_eq!(successor("gemini", "models/gemini-2.5-flash"), Some("gemini-3.8-flash"));
        // Still served, or the user's own server: left alone.
        assert_eq!(successor("anthropic", "claude-opus-5-5"), None);
        assert_eq!(successor("custom", "gpt-4o"), None);
    }

    #[test]
    fn model_rules() {
        assert!(valid_model(spec("groq"), "qwen/qwen3.8-27b"));
        assert!(!valid_model(spec("gemini"), "models/../x"));
        assert!(!valid_model(spec("meta"), "muse spark"));
        assert!(!valid_model(spec("meta"), ""));
    }
}
