//! App data directory, atomic file writes and the server-side workspace store.
//!
//! The workspace (asset list, options, presets) used to live in browser localStorage, which is
//! capped at ~5 MB and silently dropped thumbnails on large batches. It is now a JSON file in the
//! data directory, written atomically, so thousands of assets survive restarts and crashes.

use std::path::{Path, PathBuf};

/// Windows: %LOCALAPPDATA%\StockMetadataStudio. Elsewhere: ./sms-data. `SMS_DATA_DIR` overrides.
pub fn data_dir() -> PathBuf {
    if let Some(p) = std::env::var_os("SMS_DATA_DIR") {
        return PathBuf::from(p);
    }
    #[cfg(windows)]
    if let Some(base) = std::env::var_os("LOCALAPPDATA") {
        return PathBuf::from(base).join("StockMetadataStudio");
    }
    PathBuf::from("sms-data")
}

/// Write via temp file + fsync + rename: a crash never leaves a truncated file behind.
/// `rename` replaces the destination atomically on both Windows (MoveFileEx) and POSIX.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir)?;
    }
    let mut tmp_name = path.file_name().map(|n| n.to_os_string()).unwrap_or_default();
    tmp_name.push(".sms-tmp");
    let tmp = path.with_file_name(tmp_name);
    let result = (|| {
        let mut f = std::fs::File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    result
}

/// Stable 64-bit FNV-1a. Used for asset IDs derived from file paths, so they must not change
/// between Rust versions (std's DefaultHasher gives no such guarantee).
pub fn fnv1a64(data: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in data {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x0100_0000_01b3);
    }
    h
}

/// Asset IDs come from the UI (random) or from `fnv1a64` (folder mode). They become file names
/// in the cache, so only allow a strict alphabet — this also rules out path traversal.
pub fn valid_uid(uid: &str) -> bool {
    (4..=64).contains(&uid.len()) && uid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
}

pub struct Workspace {
    path: PathBuf,
}

impl Workspace {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join("workspace.json") }
    }

    /// Raw JSON document, or `{}` if none exists yet / it is unreadable.
    pub fn load(&self) -> serde_json::Value {
        match std::fs::read(&self.path) {
            Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|e| {
                eprintln!("Peringatan: {} rusak ({e}); disalin ke .corrupt.", self.path.display());
                let _ = std::fs::copy(&self.path, self.path.with_extension("json.corrupt"));
                serde_json::json!({})
            }),
            Err(_) => serde_json::json!({}),
        }
    }

    pub fn save(&self, doc: &serde_json::Value) -> std::io::Result<()> {
        let bytes = serde_json::to_vec(doc).map_err(std::io::Error::other)?;
        write_atomic(&self.path, &bytes)
    }

    /// Asset IDs referenced by the saved workspace (for cache garbage collection).
    pub fn referenced_uids(doc: &serde_json::Value) -> std::collections::HashSet<String> {
        doc.get("items").and_then(|v| v.as_array()).into_iter().flatten().filter_map(|it| it.get("uid").and_then(|u| u.as_str()).map(str::to_string)).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uid_validation_blocks_traversal() {
        assert!(valid_uid("a1b2c3d4"));
        assert!(valid_uid("f_0123456789abcdef"));
        assert!(!valid_uid("../etc"));
        assert!(!valid_uid("a/b/c/d"));
        assert!(!valid_uid("abc"));
        assert!(!valid_uid(""));
    }

    #[test]
    fn fnv_is_stable() {
        assert_eq!(fnv1a64(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(fnv1a64(b"a"), 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn atomic_write_roundtrip() {
        let dir = std::env::temp_dir().join(format!("sms-test-{}", std::process::id()));
        let p = dir.join("x.json");
        write_atomic(&p, b"{\"a\":1}").unwrap();
        write_atomic(&p, b"{\"a\":2}").unwrap();
        assert_eq!(std::fs::read(&p).unwrap(), b"{\"a\":2}");
        assert!(!dir.join("x.json.sms-tmp").exists());
        let _ = std::fs::remove_dir_all(dir);
    }
}
