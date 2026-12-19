//! Optional video frame extraction through an FFmpeg installed on the user's machine, for
//! codecs WebView2/Chromium cannot decode (HEVC/H.265, ProRes, DNxHD, ...). Not bundled.
//!
//! Lookup order: `SMS_FFMPEG` → `PATH` → common Windows install folders (winget, scoop,
//! chocolatey, `C:\ffmpeg`).

use crate::external::{command, run};
use image::DynamicImage;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(90);

#[derive(Debug, Clone, serde::Serialize)]
pub struct Info {
    pub path: String,
    pub version: String,
}

fn candidates() -> Vec<PathBuf> {
    let names: &[&str] = if cfg!(windows) { &["ffmpeg.exe"] } else { &["ffmpeg"] };
    let mut extra = Vec::new();
    if cfg!(windows) {
        let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
        if let Some(local) = env("LOCALAPPDATA") {
            extra.push(local.join(r"Microsoft\WinGet\Links\ffmpeg.exe"));
            // winget package folders: Gyan.FFmpeg_*\ffmpeg-*\bin\ffmpeg.exe
            for pkg in std::fs::read_dir(local.join(r"Microsoft\WinGet\Packages")).into_iter().flatten().flatten() {
                if pkg.file_name().to_string_lossy().to_ascii_lowercase().contains("ffmpeg") {
                    for inner in std::fs::read_dir(pkg.path()).into_iter().flatten().flatten() {
                        extra.push(inner.path().join(r"bin\ffmpeg.exe"));
                    }
                }
            }
        }
        if let Some(home) = env("USERPROFILE") {
            extra.push(home.join(r"scoop\shims\ffmpeg.exe"));
        }
        if let Some(pd) = env("ProgramData") {
            extra.push(pd.join(r"chocolatey\bin\ffmpeg.exe"));
        }
        if let Some(pf) = env("ProgramFiles") {
            extra.push(pf.join(r"ffmpeg\bin\ffmpeg.exe"));
        }
        extra.push(PathBuf::from(r"C:\ffmpeg\bin\ffmpeg.exe"));
    }
    crate::external::candidates("SMS_FFMPEG", names, extra)
}

fn detect() -> Option<Info> {
    candidates().into_iter().filter(|p| p.is_file()).find_map(|exe| {
        let mut cmd = command(&exe);
        cmd.args(["-hide_banner", "-version"]);
        match run(cmd, Duration::from_secs(10)) {
            Ok((true, stdout, _)) if stdout.starts_with("ffmpeg version") => {
                let version = stdout.split_whitespace().nth(2).unwrap_or("").chars().take(32).collect();
                Some(Info { path: exe.to_string_lossy().into_owned(), version })
            }
            _ => None,
        }
    })
}

/// Detected once per process (a restart picks up a fresh install).
pub fn info() -> Option<&'static Info> {
    static INFO: OnceLock<Option<Info>> = OnceLock::new();
    INFO.get_or_init(detect).as_ref()
}

/// A representative frame, long side ≤ `max_px`. Seeks 1.5 s in (skips fade-ins and black
/// leaders), then lets the `thumbnail` filter pick the most typical of the next 30 frames.
/// Scaling happens first so the filter buffers small frames, not 30 full 4K/8K ones.
/// Clips shorter than the seek point are retried from the start. Blocking.
pub fn frame(video: &Path, max_px: u32) -> Result<DynamicImage, String> {
    let ff = info().ok_or("FFmpeg tidak terpasang.")?;
    let filter = format!("scale=w={max_px}:h={max_px}:force_original_aspect_ratio=decrease,thumbnail=30");
    let mut last_err = String::new();
    for seek in ["1.5", "0"] {
        let out = crate::external::temp_path("ff", "png");
        let mut cmd = command(Path::new(&ff.path));
        cmd.args(["-hide_banner", "-nostdin", "-loglevel", "error", "-ss", seek, "-i"])
            .arg(video)
            .args(["-an", "-sn", "-dn", "-vf", &filter, "-frames:v", "1", "-pix_fmt", "rgb24", "-y"])
            .arg(&out);
        let result = run(cmd, TIMEOUT);
        let img = image::open(&out);
        let _ = std::fs::remove_file(&out);
        match (result, img) {
            (Ok(_), Ok(img)) if img.width() > 1 && img.height() > 1 => return Ok(img),
            (Ok((_, _, stderr)), _) => last_err = stderr.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("tidak ada frame").chars().take(160).collect(),
            (Err(e), _) => return Err(e),
        }
    }
    Err(format!("FFmpeg tidak bisa mengambil frame ({last_err})."))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs only where FFmpeg is installed: encodes a short HEVC clip (a codec Chromium
    /// usually cannot play) and extracts a frame from it.
    #[test]
    fn extracts_frame_from_hevc_when_ffmpeg_is_installed() {
        let Some(ff) = info() else {
            eprintln!("FFmpeg tidak ada; test dilewati.");
            return;
        };
        let clip = crate::external::temp_path("ff-test", "mov");
        let mut cmd = command(Path::new(&ff.path));
        cmd.args(["-hide_banner", "-loglevel", "error", "-f", "lavfi", "-i", "color=c=blue:s=1920x1080:d=1", "-c:v", "libx265", "-pix_fmt", "yuv420p", "-y"]).arg(&clip);
        if !matches!(run(cmd, TIMEOUT), Ok((true, _, _))) {
            eprintln!("Encoder HEVC tidak tersedia; test dilewati.");
            return;
        }
        // 1 s clip: the 1.5 s seek finds nothing, so the retry from 0 must kick in.
        let img = frame(&clip, 1024);
        let _ = std::fs::remove_file(&clip);
        let img = img.expect("frame");
        assert_eq!((img.width(), img.height()), (1024, 576));
        let px = img.to_rgb8().get_pixel(512, 288).0;
        assert!(px[2] > 200 && px[0] < 40, "{px:?}");

        assert!(frame(Path::new("/definitely/not/here.mp4"), 512).is_err());
    }
}
