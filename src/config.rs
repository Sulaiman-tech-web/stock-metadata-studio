//! Persistent local settings (provider, model, API keys). Keys are stored only in a local
//! JSON file next to where the app runs and are never sent back to the browser in full.

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct ProviderCfg {
    pub api_key: String,
    pub model: String,
}

/// User-entered price in USD per 1 million tokens. Prices change too often to hard-code.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct Price {
    pub input: f64,
    pub output: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// "gemini" | "openai" | "anthropic"
    pub provider: String,
    pub gemini: ProviderCfg,
    pub openai: ProviderCfg,
    pub anthropic: ProviderCfg,
    /// Parallel AI requests from the UI (1..=6).
    pub concurrency: usize,
    /// Long side of the image sent to the AI: 768 ("hemat") or 1024 ("detail").
    /// Gemini bills 258 tokens per 768 px tile, so 768 px costs ~4x fewer image tokens than 1024.
    pub preview_px: u32,
    /// Model id → price per 1M tokens.
    pub prices: std::collections::BTreeMap<String, Price>,
}

/// Gemini 3.8 Flash: GA, vision, stable pricing — a good default for batch metadata.
pub const DEFAULT_GEMINI_MODEL: &str = "gemini-3.8-flash";
pub const DEFAULT_OPENAI_MODEL: &str = "gpt-4.1-mini";
pub const DEFAULT_ANTHROPIC_MODEL: &str = "claude-opus-5-5";

impl Default for Config {
    fn default() -> Self {
        Self {
            provider: "gemini".into(),
            gemini: ProviderCfg { api_key: String::new(), model: DEFAULT_GEMINI_MODEL.into() },
            openai: ProviderCfg { api_key: String::new(), model: DEFAULT_OPENAI_MODEL.into() },
            anthropic: ProviderCfg { api_key: String::new(), model: DEFAULT_ANTHROPIC_MODEL.into() },
            concurrency: 3,
            preview_px: 768,
            prices: Default::default(),
        }
    }
}

impl Config {
    pub fn normalized(mut self) -> Self {
        if !["gemini", "openai", "anthropic"].contains(&self.provider.as_str()) {
            self.provider = "gemini".into();
        }
        for (cfg, default) in [
            (&mut self.gemini, DEFAULT_GEMINI_MODEL),
            (&mut self.openai, DEFAULT_OPENAI_MODEL),
            (&mut self.anthropic, DEFAULT_ANTHROPIC_MODEL),
        ] {
            cfg.model = cfg.model.trim().to_string();
            cfg.api_key = cfg.api_key.trim().to_string();
            if cfg.model.is_empty() {
                cfg.model = default.into();
            }
        }
        // Gemini 1.x/2.x were shut down (2.5 Flash/Pro on 2026-12-01): move saved configs forward.
        if is_retired_gemini(&self.gemini.model) {
            self.gemini.model = DEFAULT_GEMINI_MODEL.into();
        }
        self.concurrency = self.concurrency.clamp(1, 6);
        self.preview_px = if self.preview_px >= 1024 { 1024 } else { 768 };
        self.prices.retain(|model, p| {
            !model.trim().is_empty() && model.len() <= 128 && p.input.is_finite() && p.output.is_finite() && p.input >= 0.0 && p.output >= 0.0 && (p.input > 0.0 || p.output > 0.0)
        });
        self
    }

    pub fn provider_cfg(&self, provider: &str) -> &ProviderCfg {
        match provider {
            "openai" => &self.openai,
            "anthropic" => &self.anthropic,
            _ => &self.gemini,
        }
    }

    pub fn provider_cfg_mut(&mut self, provider: &str) -> &mut ProviderCfg {
        match provider {
            "openai" => &mut self.openai,
            "anthropic" => &mut self.anthropic,
            _ => &mut self.gemini,
        }
    }

    /// Effective key: the saved key, else the conventional environment variable.
    pub fn effective_key(&self, provider: &str) -> String {
        let saved = &self.provider_cfg(provider).api_key;
        if !saved.is_empty() {
            return saved.clone();
        }
        let var = match provider {
            "openai" => "OPENAI_API_KEY",
            "anthropic" => "ANTHROPIC_API_KEY",
            _ => "GEMINI_API_KEY",
        };
        std::env::var(var).unwrap_or_default().trim().to_string()
    }

    pub fn key_source(&self, provider: &str) -> &'static str {
        if !self.provider_cfg(provider).api_key.is_empty() {
            "saved"
        } else if !self.effective_key(provider).is_empty() {
            "env"
        } else {
            "none"
        }
    }
}

pub fn is_retired_gemini(model: &str) -> bool {
    let m = model.trim().trim_start_matches("models/");
    m.starts_with("gemini-1.") || m.starts_with("gemini-2.") || m == "gemini-pro" || m == "gemini-pro-vision"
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
    fn mask_never_reveals_short_keys() {
        assert_eq!(mask_key(""), "");
        assert_eq!(mask_key("abc"), "••••");
        assert_eq!(mask_key("sk-1234567890abcd"), "••••abcd");
    }

    #[test]
    fn retired_gemini_models_are_migrated() {
        let mut cfg = Config::default();
        cfg.gemini.model = "gemini-2.5-flash".into();
        assert_eq!(cfg.normalized().gemini.model, DEFAULT_GEMINI_MODEL);
        let mut cfg = Config::default();
        cfg.gemini.model = "gemini-3.5-flash-lite".into();
        assert_eq!(cfg.normalized().gemini.model, "gemini-3.5-flash-lite");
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
}
