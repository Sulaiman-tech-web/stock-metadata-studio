//! Persistent local settings (provider, model, API keys, fallback chain). Keys are stored only in a local
//! JSON file next to where the app runs and are never sent back to the browser in full.

use crate::providers;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct ProviderCfg {
    pub api_key: String,
    pub model: String,
    /// Only used by providers with an editable endpoint (Ollama, custom).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub base_url: String,
}

/// User-entered price in USD per 1 million tokens. Prices change too often to hard-code.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Price {
    pub input: f64,
    pub output: f64,
}

/// Most fallback providers tried after the primary one fails.
pub const MAX_FALLBACKS: usize = 2;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Provider id from `providers::PROVIDERS`.
    pub provider: String,
    /// Provider id → its settings. Every registered provider has an entry after `normalized()`.
    /// Field-level default (empty), not the normalized `Config::default()`: otherwise a v0.4
    /// file would get default entries and its legacy keys would never be migrated.
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderCfg>,
    /// Ordered provider ids tried when the primary fails (rate limit, outage, bad key).
    pub fallback: Vec<String>,
    /// Parallel AI requests from the UI (1..=6).
    pub concurrency: usize,
    /// Long side of the image sent to the AI: 768 ("hemat") or 1024 ("detail").
    /// Gemini bills 258 tokens per 768 px tile, so 768 px costs ~4x fewer image tokens than 1024.
    pub preview_px: u32,
    /// Model id → price per 1M tokens.
    pub prices: BTreeMap<String, Price>,
    /// Which model refresh this file has been through. Field-level default (0) so files from
    /// v0.5.1 and older are recognised; afterwards the user's own choice is kept.
    #[serde(default)]
    pub models_rev: u32,
    // v0.2–v0.4 layout. Read for migration and still written (mirrored from `providers`), so
    // going back to v0.4 keeps the saved keys.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gemini: Option<ProviderCfg>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub openai: Option<ProviderCfg>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub anthropic: Option<ProviderCfg>,
}

/// Raise when `providers::is_previous_default` gets a new generation of defaults.
const MODELS_REV: u32 = 1;
const LEGACY: [&str; 3] = ["gemini", "openai", "anthropic"];

impl Default for Config {
    fn default() -> Self {
        Self {
            provider: providers::DEFAULT_PROVIDER.into(),
            providers: BTreeMap::new(),
            fallback: Vec::new(),
            concurrency: 3,
            preview_px: 768,
            prices: Default::default(),
            models_rev: MODELS_REV,
            gemini: None,
            openai: None,
            anthropic: None,
        }
        .normalized()
    }
}

impl Config {
    fn legacy_slot(&mut self, id: &str) -> &mut Option<ProviderCfg> {
        match id {
            "openai" => &mut self.openai,
            "anthropic" => &mut self.anthropic,
            _ => &mut self.gemini,
        }
    }

    pub fn normalized(mut self) -> Self {
        // Migrate the v0.4 layout: legacy fields fill entries the map does not have yet.
        for id in LEGACY {
            if let Some(old) = self.legacy_slot(id).clone() {
                self.providers.entry(id.to_string()).or_insert(old);
            }
        }
        self.providers.retain(|id, _| providers::get(id).is_some());
        for spec in providers::PROVIDERS {
            let cfg = self.providers.entry(spec.id.to_string()).or_default();
            cfg.model = cfg.model.trim().to_string();
            cfg.api_key = cfg.api_key.trim().to_string();
            cfg.base_url = cfg.base_url.trim().trim_end_matches('/').to_string();
            // An xAI account with a key keeps its price level: grok-4 is billed as grok-4.3 (below).
            let keep_price = spec.id == "xai" && !cfg.api_key.is_empty();
            let outdated = self.models_rev < MODELS_REV && !keep_price && providers::is_previous_default(spec.id, &cfg.model);
            if cfg.model.is_empty() || outdated {
                cfg.model = spec.default_model.into();
            }
            if let Some(new) = providers::successor(spec.id, &cfg.model) {
                cfg.model = new.into();
            }
            if !spec.custom_base || !providers::valid_base_url(&cfg.base_url) {
                cfg.base_url.clear();
            }
        }
        if providers::get(&self.provider).is_none() {
            self.provider = providers::DEFAULT_PROVIDER.into();
        }
        self.models_rev = MODELS_REV;
        let mut seen = vec![self.provider.clone()];
        self.fallback.retain(|id| {
            let ok = providers::get(id).is_some() && !seen.contains(id);
            seen.push(id.clone());
            ok
        });
        self.fallback.truncate(MAX_FALLBACKS);
        self.concurrency = self.concurrency.clamp(1, 6);
        self.preview_px = if self.preview_px >= 1024 { 1024 } else { 768 };
        self.prices.retain(|model, p| {
            !model.trim().is_empty() && model.len() <= 128 && p.input.is_finite() && p.output.is_finite() && p.input >= 0.0 && p.output >= 0.0 && (p.input > 0.0 || p.output > 0.0)
        });
        for id in LEGACY {
            let mirror = self.providers.get(id).cloned();
            *self.legacy_slot(id) = mirror;
        }
        self
    }

    pub fn provider_cfg(&self, provider: &str) -> ProviderCfg {
        self.providers.get(provider).cloned().unwrap_or_default()
    }

    /// Entry for a registered provider (created if missing). Callers must pass a known id.
    pub fn provider_cfg_mut(&mut self, provider: &str) -> &mut ProviderCfg {
        self.providers.entry(provider.to_string()).or_default()
    }

    /// Effective key: the saved key, else the provider's conventional environment variable(s).
    pub fn effective_key(&self, provider: &str) -> String {
        let saved = self.providers.get(provider).map(|c| c.api_key.as_str()).unwrap_or("");
        if !saved.is_empty() {
            return saved.to_string();
        }
        providers::spec(provider)
            .key_env
            .iter()
            .filter_map(|v| std::env::var(v).ok())
            .map(|v| v.trim().to_string())
            .find(|v| !v.is_empty())
            .unwrap_or_default()
    }

    pub fn key_source(&self, provider: &str) -> &'static str {
        if self.providers.get(provider).is_some_and(|c| !c.api_key.is_empty()) {
            "saved"
        } else if !self.effective_key(provider).is_empty() {
            "env"
        } else {
            "none"
        }
    }

    /// Ready to send requests: has a key, or the provider works without one.
    pub fn is_usable(&self, provider: &str) -> bool {
        let spec = providers::spec(provider);
        let has_endpoint = !providers::resolve_base_url(spec, &self.provider_cfg(provider).base_url).is_empty();
        has_endpoint && (!spec.key_required || !self.effective_key(provider).is_empty())
    }

    /// Everything the AI client needs for one provider.
    pub fn resolved(&self, provider: &str) -> Resolved {
        let spec = providers::spec(provider);
        let c = self.provider_cfg(spec.id);
        Resolved { provider: spec.id.to_string(), model: c.model, api_key: self.effective_key(spec.id), base_url: providers::resolve_base_url(spec, &c.base_url) }
    }

    /// Primary provider first, then the usable fallbacks, in order.
    pub fn chain(&self) -> Vec<Resolved> {
        let mut out = vec![self.resolved(&self.provider)];
        out.extend(self.fallback.iter().filter(|id| self.is_usable(id)).map(|id| self.resolved(id)));
        out
    }
}

#[derive(Debug, Clone)]
pub struct Resolved {
    pub provider: String,
    pub model: String,
    pub api_key: String,
    pub base_url: String,
}

#[derive(Debug, Default, Deserialize)]
pub struct ProviderUpdate {
    #[serde(default)]
    pub model: Option<String>,
    /// Non-empty → replace the saved key. Omitted/empty → keep.
    #[serde(default)]
    pub api_key: Option<String>,
    #[serde(default)]
    pub clear_key: bool,
    /// Editable-endpoint providers only. Empty → back to the default endpoint.
    #[serde(default)]
    pub base_url: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct PriceUpdate {
    pub model: String,
    pub input: f64,
    pub output: f64,
}

/// A change from the settings dialog (`POST /api/settings`).
#[derive(Debug, Default, Deserialize)]
pub struct SettingsUpdate {
    #[serde(default)]
    pub provider: Option<String>,
    #[serde(default)]
    pub concurrency: Option<usize>,
    #[serde(default)]
    pub preview_px: Option<u32>,
    /// Set (or clear, with zeros) the price of one model.
    #[serde(default)]
    pub price: Option<PriceUpdate>,
    #[serde(default)]
    pub fallback: Option<Vec<String>>,
    /// Provider id → changes for that provider.
    #[serde(default)]
    pub providers: BTreeMap<String, ProviderUpdate>,
}

impl Config {
    /// The config after `upd`, validated and normalized. `self` is left unchanged.
    pub fn apply(&self, upd: SettingsUpdate) -> Result<Config, String> {
        let mut next = self.clone();
        if let Some(p) = upd.provider {
            if providers::get(&p).is_none() {
                return Err("Penyedia AI tidak dikenal.".into());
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
            next.prices.insert(p.model.trim().to_string(), Price { input: p.input, output: p.output });
        }
        for (name, u) in upd.providers {
            let Some(spec) = providers::get(&name) else {
                return Err("Penyedia AI tidak dikenal.".into());
            };
            if let Some(b) = u.base_url.as_deref().map(str::trim).filter(|b| !b.is_empty())
                && (!spec.custom_base || !providers::valid_base_url(b))
            {
                return Err("Alamat endpoint harus diawali http:// atau https:// dan tanpa spasi.".into());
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
                // Copying from a web page or chat can add line breaks and spaces inside the key.
                let k: String = k.chars().filter(|c| !c.is_whitespace()).collect();
                if !k.chars().all(|c| c.is_ascii_graphic()) || k.len() > 512 {
                    return Err("API key berisi karakter yang tidak dikenal (mungkin yang tersalin adalah versi tersamar, misalnya \"AQ.…\"). Salin ulang dengan tombol Copy.".into());
                }
                pc.api_key = k;
            }
        }
        Ok(next.normalized())
    }

    /// What the settings dialog shows. Keys are masked: the full key never reaches the page.
    pub fn view(&self) -> serde_json::Value {
        let mut list = serde_json::Map::new();
        for spec in providers::PROVIDERS {
            let c = self.provider_cfg(spec.id);
            let key = self.effective_key(spec.id);
            list.insert(
                spec.id.to_string(),
                serde_json::json!({
                    "label": spec.label,
                    "protocol": spec.protocol,
                    "model": c.model,
                    "default_model": spec.default_model,
                    "has_key": !key.is_empty(),
                    "key_required": spec.key_required,
                    "usable": self.is_usable(spec.id),
                    "key_source": self.key_source(spec.id),
                    "key_hint": mask_key(&key),
                    "custom_base": spec.custom_base,
                    "base_url": providers::resolve_base_url(spec, &c.base_url),
                    "default_base_url": spec.base_url,
                    "list_models": spec.list_models,
                }),
            );
        }
        serde_json::json!({
            "provider": self.provider,
            "fallback": self.fallback,
            "max_fallbacks": MAX_FALLBACKS,
            "concurrency": self.concurrency,
            "preview_px": self.preview_px,
            "prices": self.prices,
            "order": providers::PROVIDERS.iter().map(|p| p.id).collect::<Vec<_>>(),
            "providers": list,
        })
    }
}

pub fn mask_key(key: &str) -> String {
    let n = key.chars().count();
    if n == 0 {
        String::new()
    } else if n <= 8 {
        "••••".into()
    } else {
        let tail: String = key.chars().skip(n - 4).collect();
        format!("••••{tail}")
    }
}

const CONFIG_FILE: &str = "stock_metadata_studio.config.json";

/// Windows: %APPDATA%\StockMetadataStudio\ (the install folder may be read-only).
/// Other OSes: current directory. `SMS_CONFIG` overrides both.
pub fn config_path() -> PathBuf {
    if let Some(p) = std::env::var_os("SMS_CONFIG") {
        return PathBuf::from(p);
    }
    #[cfg(windows)]
    if let Some(appdata) = std::env::var_os("APPDATA") {
        let dir = PathBuf::from(appdata).join("StockMetadataStudio");
        let path = dir.join(CONFIG_FILE);
        if !path.exists() {
            let _ = std::fs::create_dir_all(&dir);
            // Migrate a v0.2.x portable config (next to the .exe or in the working dir).
            let legacy = std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|d| d.join(CONFIG_FILE)))
                .filter(|p| p.exists())
                .or_else(|| Some(PathBuf::from(CONFIG_FILE)).filter(|p| p.exists()));
            if let Some(old) = legacy {
                let _ = std::fs::copy(old, &path);
            }
        }
        return path;
    }
    PathBuf::from(CONFIG_FILE)
}

pub fn load(path: &Path) -> Config {
    match std::fs::read_to_string(path) {
        Ok(text) => match serde_json::from_str::<Config>(&text) {
            Ok(cfg) => cfg.normalized(),
            Err(err) => {
                eprintln!("Peringatan: {} tidak valid ({err}). Memakai pengaturan default.", path.display());
                Config::default()
            }
        },
        Err(_) => Config::default(),
    }
}

/// Atomic save (write temp file + rename) so a crash never leaves a half-written config.
#[cfg(not(target_arch = "wasm32"))]
pub async fn save(path: &Path, cfg: &Config) -> std::io::Result<()> {
    let json = serde_json::to_vec_pretty(cfg).map_err(std::io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    tokio::fs::write(&tmp, json).await?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        // API keys inside: owner read/write only.
        tokio::fs::set_permissions(&tmp, std::fs::Permissions::from_mode(0o600)).await?;
    }
    tokio::fs::rename(&tmp, path).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cleans_pasted_keys() {
        let set = |k: &str| Config::default().apply(serde_json::from_value(serde_json::json!({ "providers": { "gemini": { "api_key": k } } })).unwrap());
        assert_eq!(set(" AQ.ab\n cd-_1 ").unwrap().provider_cfg("gemini").api_key, "AQ.abcd-_1");
        assert!(set("AQ.ab…cd").unwrap_err().contains("Salin ulang"));
        assert!(set("AIza••••1234").is_err());
    }

    #[test]
    fn mask_never_reveals_short_keys() {
        assert_eq!(mask_key(""), "");
        assert_eq!(mask_key("abc"), "••••");
        assert_eq!(mask_key("sk-1234567890abcd"), "••••abcd");
    }

    #[test]
    fn retired_gemini_models_are_migrated() {
        let mut cfg = Config::default();
        cfg.provider_cfg_mut("gemini").model = "gemini-2.5-flash".into();
        assert_eq!(cfg.normalized().provider_cfg("gemini").model, "gemini-3.8-flash");
        let mut cfg = Config::default();
        cfg.provider_cfg_mut("gemini").model = "gemini-3.5-flash-lite".into();
        assert_eq!(cfg.normalized().provider_cfg("gemini").model, "gemini-3.5-flash-lite");
    }

    #[test]
    fn v051_defaults_move_once_and_later_choices_stay() {
        let v051 = r#"{"provider":"groq","providers":{
            "groq":{"api_key":"k","model":"meta-llama/llama-4-scout-17b-16e-instruct"},
            "anthropic":{"api_key":"k","model":"claude-opus-5-5"},
            "mistral":{"api_key":"k","model":"mistral-small-latest"},
            "xai":{"api_key":"k","model":"grok-4"},
            "ollama":{"api_key":"","model":"qwen2.5vl"}}}"#;
        let cfg = serde_json::from_str::<Config>(v051).unwrap().normalized();
        let model = |c: &Config, id: &str| c.provider_cfg(id).model.clone();
        assert_eq!(model(&cfg, "groq"), "qwen/qwen3.8-27b");
        assert_eq!(model(&cfg, "anthropic"), "claude-opus-5-6");
        assert_eq!(model(&cfg, "mistral"), "mistral-small-latest");
        assert_eq!(model(&cfg, "xai"), "grok-4.3");
        assert_eq!(model(&cfg, "ollama"), "qwen2.5vl");
        assert_eq!(cfg.provider_cfg("groq").api_key, "k");
        // Picking a previous default again after the refresh is respected, also after a restart.
        let mut cfg = cfg;
        cfg.provider_cfg_mut("anthropic").model = "claude-opus-5-5".into();
        let saved = serde_json::to_string(&cfg.normalized()).unwrap();
        let again = serde_json::from_str::<Config>(&saved).unwrap().normalized();
        assert_eq!(model(&again, "anthropic"), "claude-opus-5-5");
    }

    #[test]
    fn normalized_fixes_bad_values() {
        let cfg = Config { provider: "x".into(), concurrency: 99, ..Default::default() }.normalized();
        assert_eq!(cfg.provider, "gemini");
        assert_eq!(cfg.concurrency, 6);
        assert_eq!(cfg.preview_px, 768);
    }

    #[test]
    fn prices_are_validated() {
        let mut cfg = Config::default();
        cfg.prices.insert("m1".into(), Price { input: 0.1, output: 0.4 });
        cfg.prices.insert("m2".into(), Price { input: -1.0, output: 1.0 });
        cfg.prices.insert("m3".into(), Price { input: f64::NAN, output: 1.0 });
        cfg.prices.insert("m4".into(), Price::default());
        let cfg = cfg.normalized();
        assert_eq!(cfg.prices.keys().collect::<Vec<_>>(), vec!["m1"]);
    }

    #[test]
    fn migrates_v04_config_and_keeps_it_readable_by_v04() {
        let v04 = r#"{"provider":"anthropic","gemini":{"api_key":"g-key","model":"gemini-3.6-flash"},
            "openai":{"api_key":"","model":"gpt-4.1"},"anthropic":{"api_key":"a-key","model":"claude-haiku-5-5"},"concurrency":4}"#;
        let cfg = serde_json::from_str::<Config>(v04).unwrap().normalized();
        assert_eq!(cfg.provider, "anthropic");
        assert_eq!(cfg.provider_cfg("gemini").api_key, "g-key");
        assert_eq!(cfg.provider_cfg("anthropic").model, "claude-haiku-5-5");
        assert_eq!(cfg.provider_cfg("openai").model, "gpt-6-luna");
        assert_eq!(cfg.provider_cfg("meta").model, "muse-spark-1.3");
        assert_eq!(cfg.concurrency, 4);
        let saved: serde_json::Value = serde_json::to_value(&cfg).unwrap();
        assert_eq!(saved["anthropic"]["api_key"], "a-key");
        assert_eq!(saved["providers"]["gemini"]["model"], "gemini-3.6-flash");
        // Round trip: the map wins over the mirrored legacy fields.
        let mut again = serde_json::from_value::<Config>(saved).unwrap().normalized();
        again.provider_cfg_mut("gemini").model = "gemini-4-hydrogen".into();
        assert_eq!(again.normalized().gemini.unwrap().model, "gemini-4-hydrogen");
    }

    #[test]
    fn fallback_chain_is_deduplicated_and_filtered() {
        let mut cfg = Config { provider: "meta".into(), fallback: vec!["meta".into(), "gemini".into(), "x".into(), "gemini".into(), "ollama".into(), "openai".into()], ..Default::default() };
        cfg.provider_cfg_mut("meta").api_key = "m".into();
        cfg.provider_cfg_mut("gemini").api_key = "g".into();
        let cfg = cfg.normalized();
        assert_eq!(cfg.fallback, vec!["gemini", "ollama"]);
        let chain: Vec<_> = cfg.chain().into_iter().map(|r| r.provider).collect();
        // Ollama needs no key, so it is usable without one.
        assert_eq!(chain, vec!["meta", "gemini", "ollama"]);
        assert_eq!(cfg.resolved("meta").base_url, "https://api.meta.ai/v1");
    }

    #[test]
    fn custom_endpoint_is_validated() {
        let mut cfg = Config::default();
        cfg.provider_cfg_mut("custom").base_url = "javascript:alert(1)".into();
        cfg.provider_cfg_mut("ollama").base_url = "http://192.168.1.5:11434/v1/".into();
        cfg.provider_cfg_mut("meta").base_url = "https://evil.example".into();
        let cfg = cfg.normalized();
        assert_eq!(cfg.provider_cfg("custom").base_url, "");
        assert!(!cfg.is_usable("custom"));
        assert_eq!(cfg.resolved("ollama").base_url, "http://192.168.1.5:11434/v1");
        assert_eq!(cfg.provider_cfg("meta").base_url, "");
    }
}
