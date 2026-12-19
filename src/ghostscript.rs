//! Optional full-resolution EPS/AI previews through a Ghostscript installed on the user's
//! machine. Ghostscript is AGPL, so it is never bundled: the app only calls an existing
//! install. Without it, `thumbnail.rs` (embedded thumbnails) is the fallback.
//!
//! Lookup order: `SMS_GHOSTSCRIPT` → `PATH` → (Windows) `C:\Program Files\gs\gs*\bin`.

use image::DynamicImage;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(60);

#[derive(Debug, Clone, serde::Serialize)]
pub struct Info {
    pub path: String,
    pub version: String,
}

fn command(exe: &Path) -> Command {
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

/// Run with a deadline; returns (success, stdout, stderr). Output is small (bbox lines, version).
fn run(mut cmd: Command, timeout: Duration) -> Result<(bool, String, String), String> {
    let mut child = cmd.spawn().map_err(|e| format!("Ghostscript tidak bisa dijalankan: {e}"))?;
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() >= deadline => {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Ghostscript terlalu lama (>60 detik).".into());
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(40)),
            Err(e) => return Err(format!("Ghostscript gagal: {e}")),
        }
    }
    let out = child.wait_with_output().map_err(|e| format!("Ghostscript gagal: {e}"))?;
    Ok((out.status.success(), String::from_utf8_lossy(&out.stdout).into_owned(), String::from_utf8_lossy(&out.stderr).into_owned()))
}

fn candidates() -> Vec<PathBuf> {
    let mut out = Vec::new();
    if let Some(p) = std::env::var_os("SMS_GHOSTSCRIPT").filter(|p| !p.is_empty()) {
        out.push(PathBuf::from(p));
    }
    let names: &[&str] = if cfg!(windows) { &["gswin64c.exe", "gswin32c.exe", "gs.exe"] } else { &["gs"] };
    if let Some(path) = std::env::var_os("PATH") {
        for dir in std::env::split_paths(&path) {
            out.extend(names.iter().map(|n| dir.join(n)));
        }
    }
    if cfg!(windows) {
        for root in ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(std::env::var_os) {
            let gs = PathBuf::from(root).join("gs");
            let mut versions: Vec<PathBuf> = std::fs::read_dir(&gs).into_iter().flatten().flatten().map(|e| e.path()).collect();
            versions.sort();
            for v in versions.iter().rev() {
                out.extend(names.iter().map(|n| v.join("bin").join(n)));
            }
        }
    }
    out
}

fn detect() -> Option<Info> {
    candidates().into_iter().filter(|p| p.is_file()).find_map(|exe| {
        let mut cmd = command(&exe);
        cmd.arg("--version");
        match run(cmd, Duration::from_secs(10)) {
            Ok((true, stdout, _)) if !stdout.trim().is_empty() => Some(Info { path: exe.to_string_lossy().into_owned(), version: stdout.trim().chars().take(32).collect() }),
            _ => None,
        }
    })
}

/// Detected once per process (a restart picks up a fresh install).
pub fn info() -> Option<&'static Info> {
    static INFO: OnceLock<Option<Info>> = OnceLock::new();
    INFO.get_or_init(detect).as_ref()
}

/// `%%HiResBoundingBox: x0 y0 x1 y1` (else `%%BoundingBox`) from the bbox device → (w, h) in points.
fn parse_bbox(stderr: &str) -> Option<(f64, f64)> {
    let pick = |tag: &str| {
        stderr.lines().find_map(|l| {
            let rest = l.trim().strip_prefix(tag)?;
            let n: Vec<f64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
            (n.len() == 4).then(|| (n[2] - n[0], n[3] - n[1]))
        })
    };
    pick("%%HiResBoundingBox:").or_else(|| pick("%%BoundingBox:")).filter(|(w, h)| *w > 0.5 && *h > 0.5)
}

/// Resolution (dpi) that makes the longer side at least `max_px` (the preview cache then scales
/// down to exactly that), clamped to keep renders cheap.
fn dpi_for(w_pt: f64, h_pt: f64, max_px: u32) -> u32 {
    let dpi = f64::from(max_px) * 72.0 / w_pt.max(h_pt);
    dpi.clamp(10.0, 600.0).ceil() as u32
}

fn base_args(cmd: &mut Command) {
    cmd.args(["-dSAFER", "-dBATCH", "-dNOPAUSE", "-dQUIET", "-dFirstPage=1", "-dLastPage=1"]);
}

/// Render page 1 of an EPS/AI(PDF-compatible) file, long side ≈ `max_px`. Blocking (≤ 2 runs).
pub fn render(file: &Path, max_px: u32) -> Result<DynamicImage, String> {
    let gs = info().ok_or("Ghostscript tidak terpasang.")?;
    let exe = Path::new(&gs.path);

    // Pass 1: drawn bounding box, to pick the resolution.
    let mut cmd = command(exe);
    base_args(&mut cmd);
    cmd.arg("-sDEVICE=bbox").arg("-f").arg(file);
    let (_, _, stderr) = run(cmd, TIMEOUT)?;
    let dpi = parse_bbox(&stderr).map(|(w, h)| dpi_for(w, h, max_px)).unwrap_or(150);

    // Pass 2: render to a temporary PNG (white background, anti-aliased).
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let out = std::env::temp_dir().join(format!("sms-gs-{}-{n}.png", std::process::id()));
    let mut cmd = command(exe);
    base_args(&mut cmd);
    cmd.args(["-sDEVICE=png16m", "-dTextAlphaBits=4", "-dGraphicsAlphaBits=4", "-dEPSCrop", "-dUseCropBox"])
        .arg(format!("-r{dpi}"))
        .arg(format!("-sOutputFile={}", out.display()))
        .arg("-f")
        .arg(file);
    let result = run(cmd, TIMEOUT);
    let img = image::open(&out);
    let _ = std::fs::remove_file(&out);
    let (ok, _, stderr) = result?;
    match img {
        Ok(img) if img.width() > 1 && img.height() > 1 && !is_blank(&img) => Ok(img),
        Ok(_) if ok => Err("Ghostscript menghasilkan gambar kosong.".into()),
        _ => {
            let why: String = stderr.lines().find(|l| !l.trim().is_empty()).unwrap_or(if ok { "tidak ada output" } else { "gagal" }).chars().take(160).collect();
            Err(format!("Ghostscript tidak bisa merender file ini ({why})."))
        }
    }
}

/// Uniform image (nothing drawn, or an empty page): not a usable preview.
fn is_blank(img: &DynamicImage) -> bool {
    let small = img.thumbnail(64, 64).to_rgb8();
    let first = small.get_pixel(0, 0).0;
    small.pixels().all(|p| p.0.iter().zip(first).all(|(a, b)| a.abs_diff(b) <= 6))
}

/// Illustrator files saved without "Create PDF Compatible File" render as a text page saying
/// so instead of the artwork; the embedded thumbnail is the better preview for those.
pub fn lacks_pdf_content(bytes: &[u8]) -> bool {
    const MARK: &[u8] = b"saved without PDF Content";
    bytes.windows(MARK.len()).any(|w| w == MARK)
}

/// Same, for bytes received from the browser: written to a temp file first.
pub fn render_bytes(bytes: &[u8], max_px: u32) -> Result<DynamicImage, String> {
    info().ok_or("Ghostscript tidak terpasang.")?;
    static SEQ: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let ext = if bytes.starts_with(b"%PDF") { "pdf" } else { "eps" };
    let tmp = std::env::temp_dir().join(format!("sms-gs-in-{}-{n}.{ext}", std::process::id()));
    std::fs::write(&tmp, bytes).map_err(|e| format!("Gagal menulis file sementara: {e}"))?;
    let r = render(&tmp, max_px);
    let _ = std::fs::remove_file(&tmp);
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blank_and_pdf_content_markers() {
        assert!(is_blank(&DynamicImage::ImageRgb8(image::RgbImage::from_pixel(300, 200, image::Rgb([255; 3])))));
        let mut img = image::RgbImage::from_pixel(300, 200, image::Rgb([255; 3]));
        for x in 100..200 {
            for y in 50..150 {
                img.put_pixel(x, y, image::Rgb([0, 0, 255]));
            }
        }
        assert!(!is_blank(&DynamicImage::ImageRgb8(img)));
        assert!(lacks_pdf_content(b"%PDF ... This is an Adobe Illustrator File that was saved without PDF Content. ..."));
        assert!(!lacks_pdf_content(b"%PDF-1.6 normal"));
    }

    #[test]
    fn bbox_and_dpi() {
        let s = "GPL Ghostscript\n%%BoundingBox: 10 20 410 320\n%%HiResBoundingBox: 10.5 20.0 410.5 320.0\n";
        assert_eq!(parse_bbox(s), Some((400.0, 300.0)));
        assert_eq!(parse_bbox("%%BoundingBox: 0 0 612 792"), Some((612.0, 792.0)));
        assert_eq!(parse_bbox("%%BoundingBox: 0 0 0 0"), None);
        assert_eq!(parse_bbox("nothing"), None);
        assert_eq!(dpi_for(400.0, 300.0, 1024), 185);
        assert_eq!(dpi_for(10_000.0, 100.0, 1024), 10);
        assert_eq!(dpi_for(20.0, 20.0, 1024), 600);
    }

    /// Runs only where Ghostscript is installed (CI images may not have it).
    #[test]
    fn renders_eps_when_ghostscript_is_installed() {
        if info().is_none() {
            eprintln!("Ghostscript tidak ada; test render dilewati.");
            return;
        }
        let eps = b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 400 300\n1 0 0 setrgbcolor 0 0 400 300 rectfill\n0 0 1 setrgbcolor 100 75 200 150 rectfill\nshowpage\n%%EOF\n";
        let img = render_bytes(eps, 1024).expect("render");
        let long = img.width().max(img.height());
        assert!((1024..=1040).contains(&long), "{}x{}", img.width(), img.height());
        let center = img.to_rgb8().get_pixel(img.width() / 2, img.height() / 2).0;
        assert!(center[2] > 200 && center[0] < 50, "center {center:?}");
        assert!(render_bytes(b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 10 10\nthis is not postscript (\n", 256).is_err());
        // Nothing drawn → blank page → rejected.
        assert!(render_bytes(b"%!PS-Adobe-3.0 EPSF-3.0\n%%BoundingBox: 0 0 400 300\nshowpage\n", 256).is_err());
    }
}
