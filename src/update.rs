//! In-app updates for the installed Windows app.
//!
//! The site publishes `update.json` and the matching installer (see scripts/build-web.sh). The app
//! downloads the installer, checks its SHA-256, starts it silently and exits; the installer
//! replaces the program files, leaves settings and work alone, and opens the app again.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::AsyncWriteExt;

/// Fixed when the program is built (never read at run time), so nothing on the computer can point
/// updates somewhere else. SMS_UPDATE_BASE is for testing against a local server.
const BASE: &str = match option_env!("SMS_UPDATE_BASE") {
    Some(b) => b,
    None => "https://sulaiman-tech-web.github.io/stock-metadata-studio",
};
pub const CURRENT: &str = env!("CARGO_PKG_VERSION");
const MAX_INSTALLER: u64 = 200 * 1024 * 1024;

pub static DOWNLOADED: AtomicU64 = AtomicU64::new(0);

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Release {
    pub version: String,
    pub sha256: String,
    pub size: u64,
    #[serde(default)]
    pub notes: Vec<String>,
}

fn parse(v: &str) -> Option<[u32; 3]> {
    let mut parts = v.split('.').map(|p| if p.bytes().all(|b| b.is_ascii_digit()) { p.parse().ok() } else { None });
    let out = [parts.next()??, parts.next()??, parts.next()??];
    parts.next().is_none().then_some(out)
}

pub fn is_newer(candidate: &str, current: &str) -> bool {
    matches!((parse(candidate), parse(current)), (Some(a), Some(b)) if a > b)
}

/// The installed copy has its uninstaller next to it; the portable ZIP and other systems do not.
pub fn install_dir() -> Option<PathBuf> {
    if !cfg!(windows) {
        return None;
    }
    let dir = std::env::current_exe().ok()?.parent()?.to_path_buf();
    dir.join("Uninstall.exe").is_file().then_some(dir)
}

pub async fn latest(http: &reqwest::Client) -> Result<Release, String> {
    let fail = |e: reqwest::Error| format!("Tidak bisa mengecek pembaruan. Periksa koneksi internet. ({})", e.without_url());
    let r: Release = http.get(format!("{BASE}/update.json")).timeout(Duration::from_secs(20)).send().await.and_then(|r| r.error_for_status()).map_err(fail)?.json().await.map_err(fail)?;
    // The version becomes part of a URL and a file name.
    if parse(&r.version).is_none() || r.size == 0 || r.size > MAX_INSTALLER {
        return Err("Informasi pembaruan tidak valid.".into());
    }
    Ok(r)
}

async fn sha256_of(path: &Path) -> Option<String> {
    let bytes = tokio::fs::read(path).await.ok()?;
    Some(hex(&Sha256::digest(&bytes)))
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// Downloads the installer into `dir`; only a file with the published checksum gets the final name.
pub async fn download(http: &reqwest::Client, r: &Release, dir: &Path) -> Result<PathBuf, String> {
    let target = dir.join(format!("StockMetadataStudio-Setup-{}.exe", r.version));
    if sha256_of(&target).await.is_some_and(|h| h.eq_ignore_ascii_case(&r.sha256)) {
        return Ok(target);
    }
    clean(dir);
    let disk = |e: std::io::Error| format!("Pembaruan tidak bisa disimpan: {e}");
    let net = |e: reqwest::Error| format!("Unduhan pembaruan terputus. Coba lagi. ({})", e.without_url());
    tokio::fs::create_dir_all(dir).await.map_err(disk)?;
    DOWNLOADED.store(0, Ordering::Relaxed);
    let url = format!("{BASE}/download/StockMetadataStudio-Setup-{}.exe", r.version);
    let mut resp = http.get(url).timeout(Duration::from_secs(30 * 60)).send().await.and_then(|r| r.error_for_status()).map_err(net)?;
    let part = target.with_extension("part");
    let mut file = tokio::fs::File::create(&part).await.map_err(disk)?;
    let (mut hash, mut got) = (Sha256::new(), 0u64);
    while let Some(chunk) = resp.chunk().await.map_err(net)? {
        got += chunk.len() as u64;
        if got > r.size {
            break; // not the published file: the check below refuses it
        }
        hash.update(&chunk);
        file.write_all(&chunk).await.map_err(disk)?;
        DOWNLOADED.store(got, Ordering::Relaxed);
    }
    file.sync_all().await.map_err(disk)?;
    drop(file);
    if got != r.size || !hex(&hash.finalize()).eq_ignore_ascii_case(&r.sha256) {
        let _ = tokio::fs::remove_file(&part).await;
        return Err("File pembaruan rusak atau tidak cocok, jadi tidak dipasang. Coba lagi beberapa menit lagi.".into());
    }
    tokio::fs::rename(&part, &target).await.map_err(disk)?;
    Ok(target)
}

/// Removes installers of earlier updates (ours alone live in this folder).
pub fn clean(dir: &Path) {
    let _ = std::fs::remove_dir_all(dir);
}

/// Starts the installer in update mode. The caller must exit right after, so files can be replaced.
#[cfg(windows)]
pub fn launch(installer: &Path, install_dir: &Path) -> Result<(), String> {
    use std::os::windows::process::CommandExt;
    std::process::Command::new(installer)
        .args(["/S", "/UPDATE"])
        // NSIS reads /D= up to the end of the line: last, and without quotes.
        .raw_arg(format!("/D={}", install_dir.display()))
        .current_dir(installer.parent().unwrap_or(install_dir))
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("Installer pembaruan tidak bisa dijalankan (mungkin diblokir antivirus): {e}"))
}

#[cfg(not(windows))]
pub fn launch(_: &Path, _: &Path) -> Result<(), String> {
    Err("Pembaruan otomatis hanya untuk aplikasi Windows.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compares_versions() {
        assert!(is_newer("0.10.0", "0.9.9"));
        assert!(is_newer("1.0.0", "0.99.0"));
        for old in ["0.9.0", "0.8.9", "0.9", "", "9.9.9-x", "../1.0.0", "1.0.0.0", "+1.0.0"] {
            assert!(!is_newer(old, "0.9.0"), "{old}");
        }
    }
}
