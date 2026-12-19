//! Running optional external tools (Ghostscript, FFmpeg) that the user installed themselves.
//! Arguments are passed as an argv list (no shell), stdin is closed, every run has a deadline,
//! and on Windows no console window flashes up.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

pub fn command(exe: &Path) -> Command {
    let mut cmd = Command::new(exe);
    cmd.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// Run with a deadline; returns (success, stdout, stderr). Callers keep output small
/// (quiet log levels, results written to files), so the pipes never fill up.
pub fn run(mut cmd: Command, timeout: Duration) -> Result<(bool, String, String), String> {
    let name = cmd.get_program().to_string_lossy().into_owned();
    let mut child = cmd.spawn().map_err(|e| format!("{name} tidak bisa dijalankan: {e}"))?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!("Proses terlalu lama (>{} detik).", timeout.as_secs()));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(format!("Proses gagal: {e}")),
        }
    }
    let out = child.wait_with_output().map_err(|e| format!("Proses gagal: {e}"))?;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned()))
}

/// `env` override, then each `names` entry in every `PATH` directory, then `extra` paths.
pub fn candidates(env: &str, names: &[&str], extra: Vec<PathBuf>) -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os(env).filter(|p| !p.is_empty()) {
        out.push(PathBuf::from(p));
    }
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            out.extend(names.iter().map(|n| dir.join(n)));
        }
    }
    out.extend(extra);
    out
}

/// Unique temporary file path (the caller deletes it).
pub fn temp_path(prefix: &str, ext: &str) -> PathBuf {
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    std::env::temp_dir().join(format!("sms-{prefix}-{}-{n}.{ext}", std::process::id()))
}
