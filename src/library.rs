//! Asset library: folder scanning, the uid → file registry, and the preview/thumbnail cache.
//!
//! Every asset gets a 1024 px JPEG preview stored once in `<data>/previews/<uid>.jpg`:
//! * folder mode: decoded server-side from the original (JPG/PNG/WEBP/TIFF/GIF/BMP);
//! * drag & drop, SVG and video: rendered by the browser and uploaded once.
//!
//! The AI request then reads the cached preview, so retries never re-upload and previews
//! survive restarts. Thumbnails (240 px) are derived from the preview and served by URL, which
//! keeps the UI light with thousands of assets (no base64 in the DOM or in localStorage).

use crate::storage::{fnv1a64, valid_uid, write_atomic};
use image::{DynamicImage, GenericImageView, imageops::FilterType};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

pub const PREVIEW_PX: u32 = 1024;
pub const THUMB_PX: u32 = 240;
/// Hard cap per scan, so pointing the app at C:\ does not hang it.
pub const MAX_SCAN_FILES: usize = 20_000;
const MAX_UPLOAD_BYTES: usize = 8 * 1024 * 1024;
/// Original files the browser could not decode (TIFF, EPS/AI) are sent whole.
pub const MAX_SOURCE_BYTES: usize = 200 * 1024 * 1024;

const RASTER_EXT: &[&str] = &["jpg", "jpeg", "png", "webp", "tif", "tiff", "gif", "bmp"];
const VECTOR_EXT: &[&str] = &["eps", "ai"];
pub const VIDEO_EXT: &[&str] = &["mp4", "mov", "webm", "m4v"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AssetEntry {
    /// Main file (what gets uploaded to the portal).
    pub path: PathBuf,
    /// File the preview is made from (same as `path`, or e.g. the JPG next to an EPS).
    pub preview_path: Option<PathBuf>,
}

#[derive(Debug, Serialize)]
pub struct ScannedAsset {
    pub uid: String,
    pub filename: String,
    pub path: String,
    pub files: Vec<String>,
    pub kind: &'static str,
    /// The server can build the preview itself (raster preview file).
    pub server_preview: bool,
    /// The browser must render the preview (SVG / video) from `/api/assets/{uid}/raw`.
    pub browser_preview: bool,
    pub size: u64,
    /// Metadata already embedded in the file (IPTC/XMP), if requested and present.
    pub embedded: Option<EmbeddedView>,
}

#[derive(Debug, Serialize)]
pub struct EmbeddedView {
    pub title: String,
    pub description: String,
    pub keywords: Vec<String>,
}

fn ext_of(p: &Path) -> String {
    p.extension().and_then(|e| e.to_str()).unwrap_or("").to_ascii_lowercase()
}

pub fn kind_for(ext: &str) -> &'static str {
    if VECTOR_EXT.contains(&ext) || ext == "svg" {
        "vector"
    } else if VIDEO_EXT.contains(&ext) {
        "video"
    } else {
        "photo"
    }
}

fn is_supported(ext: &str) -> bool {
    RASTER_EXT.contains(&ext) || VECTOR_EXT.contains(&ext) || VIDEO_EXT.contains(&ext) || ext == "svg"
}

/// Stable uid from the canonical path (case-insensitive on Windows, like the filesystem).
pub fn uid_for(path: &Path) -> String {
    let s = path.to_string_lossy();
    let key = if cfg!(windows) { s.to_lowercase() } else { s.into_owned() };
    format!("f{:016x}", fnv1a64(key.as_bytes()))
}

fn collect(dir: &Path, recursive: bool, depth: u8, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    let mut entries: Vec<_> = std::fs::read_dir(dir)?.filter_map(Result::ok).collect();
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        if out.len() >= MAX_SCAN_FILES {
            break;
        }
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name.starts_with('.') || name.ends_with(".sms-tmp") {
            continue;
        }
        let Ok(ft) = e.file_type() else { continue };
        let p = e.path();
        if ft.is_dir() {
            if recursive && depth < 4 {
                let _ = collect(&p, recursive, depth + 1, out); // unreadable subfolders are skipped
            }
        } else if ft.is_file() && is_supported(&ext_of(&p)) {
            out.push(p);
        }
    }
    Ok(())
}

/// Scan a folder and group files by (directory, stem): `flower.eps` + `flower.jpg` = 1 asset.
/// Scan output: assets for the UI, registry entries, and whether the file cap was hit.
pub type ScanResult = (Vec<ScannedAsset>, Vec<(String, AssetEntry)>, bool);

pub fn scan(dir: &Path, recursive: bool, read_embedded: bool) -> Result<ScanResult, String> {
    let dir = dir.canonicalize().map_err(|e| format!("Folder tidak ditemukan: {e}"))?;
    if !dir.is_dir() {
        return Err("Path tersebut bukan folder.".into());
    }
    let mut files = Vec::new();
    collect(&dir, recursive, 0, &mut files).map_err(|e| format!("Folder tidak bisa dibaca: {e}"))?;
    let truncated = files.len() >= MAX_SCAN_FILES;

    let mut groups: Vec<(PathBuf, String, Vec<PathBuf>)> = Vec::new();
    let mut index: HashMap<(PathBuf, String), usize> = HashMap::new();
    for f in files {
        let parent = f.parent().map(Path::to_path_buf).unwrap_or_default();
        let stem = f.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
        let key = (parent.clone(), stem.clone());
        match index.get(&key) {
            Some(&i) => groups[i].2.push(f),
            None => {
                index.insert(key, groups.len());
                groups.push((parent, stem, vec![f]));
            }
        }
    }

    let main_rank = |p: &PathBuf| {
        let e = ext_of(p);
        if VECTOR_EXT.contains(&e.as_str()) {
            0
        } else if e == "svg" {
            1
        } else if VIDEO_EXT.contains(&e.as_str()) {
            2
        } else {
            3
        }
    };
    let preview_rank = |p: &PathBuf| {
        let e = ext_of(p);
        if RASTER_EXT.contains(&e.as_str()) {
            0
        } else if e == "svg" {
            1
        } else if VIDEO_EXT.contains(&e.as_str()) {
            2
        } else {
            9
        }
    };

    let mut assets = Vec::new();
    let mut entries = Vec::new();
    for (_, _, mut group) in groups {
        group.sort();
        let main = group.iter().min_by_key(|p| main_rank(p)).cloned().unwrap_or_default();
        let preview = group.iter().filter(|p| preview_rank(p) < 9).min_by_key(|p| preview_rank(p)).cloned();
        let preview_ext = preview.as_deref().map(ext_of).unwrap_or_default();
        // EPS/AI without a companion raster: the server tries the thumbnail embedded in the file.
        let preview = preview.or_else(|| VECTOR_EXT.contains(&ext_of(&main).as_str()).then(|| main.clone()));
        let preview_ext = preview.as_deref().map(ext_of).unwrap_or(preview_ext);
        let server_preview = RASTER_EXT.contains(&preview_ext.as_str()) || VECTOR_EXT.contains(&preview_ext.as_str());
        let browser_preview = !server_preview && preview.is_some();
        let uid = uid_for(&main);
        let embedded = if read_embedded { crate::embed::read_file(&main).map(|m| EmbeddedView { title: m.title, description: m.description, keywords: m.keywords }) } else { None };
        assets.push(ScannedAsset {
            uid: uid.clone(),
            filename: main.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
            path: main.to_string_lossy().into_owned(),
            files: group.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect(),
            kind: kind_for(&ext_of(&main)),
            server_preview,
            browser_preview,
            size: std::fs::metadata(&main).map(|m| m.len()).unwrap_or(0),
            embedded,
        });
        entries.push((uid, AssetEntry { path: main, preview_path: preview }));
    }
    Ok((assets, entries, truncated))
}

/// uid → file registry for folder-mode assets. Only paths found by `scan` are ever read or
/// written through the API: the UI references assets by uid, never by raw path.
pub struct Registry {
    file: PathBuf,
    map: HashMap<String, AssetEntry>,
}

impl Registry {
    pub fn load(dir: &Path) -> Self {
        let file = dir.join("assets.json");
        let map = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Self { file, map }
    }
    pub fn get(&self, uid: &str) -> Option<&AssetEntry> {
        self.map.get(uid)
    }
    pub fn insert_all(&mut self, entries: Vec<(String, AssetEntry)>) {
        self.map.extend(entries);
    }
    pub fn retain(&mut self, keep: &std::collections::HashSet<String>) {
        self.map.retain(|k, _| keep.contains(k));
    }
    pub fn save(&self) -> std::io::Result<()> {
        write_atomic(&self.file, &serde_json::to_vec(&self.map).map_err(std::io::Error::other)?)
    }
}

/// Preview/thumbnail cache on disk.
pub struct Cache {
    previews: PathBuf,
    thumbs: PathBuf,
}

#[derive(Debug)]
pub struct PreviewInfo {
    pub dhash: String,
    /// "image" (decoded file), "ghostscript" (rendered vector), "embedded" (thumbnail in EPS/AI),
    /// "ffmpeg" (video frame).
    pub source: &'static str,
}

fn is_vector_bytes(b: &[u8]) -> bool {
    b.starts_with(b"%!PS") || b.starts_with(&[0xC5, 0xD0, 0xD3, 0xC6]) || b.starts_with(b"%PDF")
}

// Facts only: the UI adds what to do (companion JPG, Ghostscript) based on what is installed.
const NO_VECTOR_PREVIEW: &str = "File EPS/AI ini tidak punya pratinjau tersemat.";

/// EPS/AI: full render through Ghostscript when installed, else the embedded thumbnail.
/// `render` is only called when Ghostscript was found.
fn vector_preview(bytes: &[u8], render: impl FnOnce() -> Result<DynamicImage, String>) -> Result<(DynamicImage, &'static str), String> {
    let gs_err = if crate::ghostscript::info().is_some() && !crate::ghostscript::lacks_pdf_content(bytes) {
        match render() {
            Ok(img) => return Ok((img, "ghostscript")),
            Err(e) => Some(e),
        }
    } else {
        None
    };
    match crate::thumbnail::extract(bytes) {
        Some(img) => Ok((img, "embedded")),
        None => Err(match gs_err {
            Some(e) => format!("{e} File juga tidak punya pratinjau tersemat."),
            None => NO_VECTOR_PREVIEW.to_string(),
        }),
    }
}

/// Raster decode; PostScript/PDF bytes go through `vector_preview`.
fn decode_any(bytes: &[u8]) -> Result<(DynamicImage, &'static str), String> {
    if is_vector_bytes(bytes) {
        return vector_preview(bytes, || crate::ghostscript::render_bytes(bytes, PREVIEW_PX));
    }
    image::load_from_memory(bytes).map(|img| (img, "image")).map_err(|e| format!("Format gambar tidak bisa dibaca: {e}"))
}

impl Cache {
    pub fn new(dir: &Path) -> Self {
        let c = Self { previews: dir.join("previews"), thumbs: dir.join("thumbs") };
        let _ = std::fs::create_dir_all(&c.previews);
        let _ = std::fs::create_dir_all(&c.thumbs);
        c
    }

    fn preview_path(&self, uid: &str) -> Option<PathBuf> {
        valid_uid(uid).then(|| self.previews.join(format!("{uid}.jpg")))
    }
    fn thumb_path(&self, uid: &str) -> Option<PathBuf> {
        valid_uid(uid).then(|| self.thumbs.join(format!("{uid}.jpg")))
    }

    pub fn has_preview(&self, uid: &str) -> bool {
        self.preview_path(uid).is_some_and(|p| p.exists())
    }

    fn store(&self, uid: &str, img: &DynamicImage, source: &'static str) -> Result<PreviewInfo, String> {
        let path = self.preview_path(uid).ok_or("ID aset tidak valid.")?;
        let preview = fit(img, PREVIEW_PX);
        write_atomic(&path, &encode_jpeg(&preview, 85)?).map_err(|e| format!("Gagal menyimpan pratinjau: {e}"))?;
        if let Some(t) = self.thumb_path(uid) {
            let _ = std::fs::remove_file(t); // regenerate from the new preview on next request
        }
        Ok(PreviewInfo { dhash: dhash_hex(&preview), source })
    }

    /// Store a browser-rendered preview (JPEG/PNG/WEBP bytes). Blocking.
    pub fn store_upload(&self, uid: &str, bytes: &[u8]) -> Result<PreviewInfo, String> {
        if bytes.len() > MAX_UPLOAD_BYTES {
            return Err("Pratinjau terlalu besar (maks. 8 MB).".into());
        }
        let img = image::load_from_memory(bytes).map_err(|e| format!("Pratinjau bukan gambar yang valid: {e}"))?;
        self.store(uid, &img, "image")
    }

    /// Store a preview from an original file the browser could not decode: a raster format the
    /// `image` crate reads (TIFF, BMP, ...) or the thumbnail embedded in an EPS/AI. Blocking.
    pub fn store_source(&self, uid: &str, bytes: &[u8]) -> Result<PreviewInfo, String> {
        if bytes.len() > MAX_SOURCE_BYTES {
            return Err("File terlalu besar untuk dibuat pratinjau (maks. 200 MB).".into());
        }
        let (img, source) = decode_any(bytes)?;
        self.store(uid, &img, source)
    }

    /// Build the preview from a file on disk (folder mode). Blocking; can take ~1 s on 50 MP.
    pub fn store_from_file(&self, uid: &str, path: &Path) -> Result<PreviewInfo, String> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        if VIDEO_EXT.contains(&ext_of(path).as_str()) || ext_of(path) == "tmpvideo" {
            let img = crate::ffmpeg::frame(path, PREVIEW_PX).map_err(|e| format!("{name}: {e}"))?;
            return self.store(uid, &img, "ffmpeg");
        }
        if VECTOR_EXT.contains(&ext_of(path).as_str()) {
            let meta = std::fs::metadata(path).map_err(|e| format!("Tidak bisa membuka {name}: {e}"))?;
            if meta.len() as usize > MAX_SOURCE_BYTES {
                return Err(format!("{name} terlalu besar untuk dicari pratinjaunya (maks. 200 MB)."));
            }
            let bytes = std::fs::read(path).map_err(|e| format!("Tidak bisa membuka {name}: {e}"))?;
            let (img, source) = vector_preview(&bytes, || crate::ghostscript::render(path, PREVIEW_PX)).map_err(|e| format!("{name}: {e}"))?;
            return self.store(uid, &img, source);
        }
        let reader = image::ImageReader::open(path).map_err(|e| format!("Tidak bisa membuka {}: {e}", path.display()))?;
        let img = reader
            .with_guessed_format()
            .map_err(|e| e.to_string())?
            .decode()
            .map_err(|e| format!("Gagal membaca gambar {name}: {e}"))?;
        self.store(uid, &img, "image")
    }

    /// dHash of an existing preview (for duplicate detection after a restart).
    pub fn dhash(&self, uid: &str) -> Option<String> {
        let img = image::open(self.preview_path(uid)?).ok()?;
        Some(dhash_hex(&img))
    }

    pub fn thumb(&self, uid: &str) -> Result<Vec<u8>, String> {
        let tp = self.thumb_path(uid).ok_or("ID aset tidak valid.")?;
        if let Ok(b) = std::fs::read(&tp) {
            return Ok(b);
        }
        let pp = self.preview_path(uid).ok_or("ID aset tidak valid.")?;
        let img = image::open(&pp).map_err(|_| "Pratinjau belum ada.".to_string())?;
        let bytes = encode_jpeg(&fit(&img, THUMB_PX), 78)?;
        let _ = write_atomic(&tp, &bytes);
        Ok(bytes)
    }

    /// JPEG for the AI request, at most `max_px` on the long side. Blocking.
    pub fn analysis_jpeg(&self, uid: &str, max_px: u32) -> Option<Vec<u8>> {
        let pp = self.preview_path(uid)?;
        let bytes = std::fs::read(&pp).ok()?;
        if max_px >= PREVIEW_PX {
            return Some(bytes);
        }
        let img = image::load_from_memory(&bytes).ok()?;
        encode_jpeg(&fit(&img, max_px), 82).ok()
    }

    /// Delete cached files whose uid is not in `keep`. Returns the number removed.
    pub fn gc(&self, keep: &std::collections::HashSet<String>) -> usize {
        let mut removed = 0;
        for dir in [&self.previews, &self.thumbs] {
            for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
                let name = e.file_name();
                let stem = name.to_string_lossy();
                let uid = stem.trim_end_matches(".jpg");
                if !keep.contains(uid) && std::fs::remove_file(e.path()).is_ok() {
                    removed += 1;
                }
            }
        }
        removed
    }
}

fn fit(img: &DynamicImage, max_px: u32) -> DynamicImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max_px {
        return img.clone();
    }
    // Triangle is ~3x faster than Lanczos3 and visually equivalent at preview sizes.
    img.resize(max_px, max_px, FilterType::Triangle)
}

fn encode_jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
    // JPEG has no alpha: composite transparent areas (PNG/SVG renders) onto white, not black.
    let rgb = if img.color().has_alpha() { flatten_on_white(img) } else { img.to_rgb8() };
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, quality).encode_image(&rgb).map_err(|e| format!("Gagal membuat JPEG: {e}"))?;
    Ok(out)
}

fn flatten_on_white(img: &DynamicImage) -> image::RgbImage {
    let rgba = img.to_rgba8();
    image::RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let p = rgba.get_pixel(x, y).0;
        let a = p[3] as u32;
        let mix = |c: u8| ((c as u32 * a + 255 * (255 - a)) / 255) as u8;
        image::Rgb([mix(p[0]), mix(p[1]), mix(p[2])])
    })
}

/// Difference hash: 9×8 grayscale, one bit per horizontal gradient. Robust to resizing and
/// recompression; Hamming distance ≤ 6 of 64 means "visually near-identical".
pub fn dhash(img: &DynamicImage) -> u64 {
    let small = img.resize_exact(9, 8, FilterType::Triangle).to_luma8();
    let mut h = 0u64;
    for y in 0..8 {
        for x in 0..8 {
            h <<= 1;
            if small.get_pixel(x, y).0[0] < small.get_pixel(x + 1, y).0[0] {
                h |= 1;
            }
        }
    }
    h
}

pub fn dhash_hex(img: &DynamicImage) -> String {
    format!("{:016x}", dhash(img))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("sms-lib-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    fn gradient(w: u32, h: u32, flip: bool) -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, _| {
            let v = (x * 255 / w) as u8;
            image::Rgb([if flip { 255 - v } else { v }; 3])
        }))
    }

    #[test]
    fn scan_groups_vector_with_preview_and_reads_embedded() {
        let d = tmpdir("scan");
        gradient(64, 48, false).save(d.join("Flower.jpg")).unwrap();
        std::fs::write(d.join("flower.eps"), b"%!PS-Adobe").unwrap();
        gradient(64, 48, true).save(d.join("sky.png")).unwrap();
        std::fs::write(d.join("clip.mp4"), b"\0\0\0 ftyp").unwrap();
        std::fs::write(d.join("notes.txt"), b"x").unwrap();
        crate::embed::write_file(&d.join("sky.png"), &crate::embed::EmbeddedMeta { title: "Blue sky".into(), description: String::new(), keywords: vec!["sky".into()] }).unwrap();

        let (assets, entries, truncated) = scan(&d, false, true).unwrap();
        assert!(!truncated);
        assert_eq!(assets.len(), 3);
        let flower = assets.iter().find(|a| a.filename == "flower.eps").expect("eps is the main file");
        assert_eq!(flower.kind, "vector");
        assert!(flower.server_preview && !flower.browser_preview);
        assert_eq!(flower.files.len(), 2);
        let clip = assets.iter().find(|a| a.filename == "clip.mp4").unwrap();
        assert!(clip.browser_preview && !clip.server_preview);
        let sky = assets.iter().find(|a| a.filename == "sky.png").unwrap();
        assert_eq!(sky.embedded.as_ref().unwrap().title, "Blue sky");
        let (_, e) = entries.iter().find(|(u, _)| *u == flower.uid).unwrap();
        assert!(e.preview_path.as_ref().unwrap().ends_with("Flower.jpg"));
        // Stable uids across scans.
        assert_eq!(scan(&d, false, false).unwrap().0[0].uid, assets[0].uid);
        let _ = std::fs::remove_dir_all(d);
    }

    fn xmp_eps(img: &DynamicImage) -> Vec<u8> {
        use base64::Engine;
        let mut jpeg = std::io::Cursor::new(Vec::new());
        img.write_to(&mut jpeg, image::ImageFormat::Jpeg).unwrap();
        let b64 = base64::engine::general_purpose::STANDARD.encode(jpeg.into_inner());
        format!("%!PS-Adobe-3.1 EPSF-3.0\n<xmpGImg:image>{b64}</xmpGImg:image>\n%%EOF").into_bytes()
    }

    #[test]
    fn lone_vector_uses_embedded_thumbnail_and_tiff_decodes_server_side() {
        let d = tmpdir("lonevec");
        std::fs::write(d.join("leaf.eps"), xmp_eps(&gradient(256, 200, false))).unwrap();
        std::fs::write(d.join("bare.ai"), b"%PDF-1.6 no thumbnail").unwrap();
        let (assets, entries, _) = scan(&d, false, false).unwrap();
        let leaf = assets.iter().find(|a| a.filename == "leaf.eps").unwrap();
        assert!(leaf.server_preview && !leaf.browser_preview);
        let cache = Cache::new(&d.join("cache"));
        for (uid, e) in &entries {
            let r = cache.store_from_file(uid, e.preview_path.as_ref().unwrap());
            if e.path.ends_with("leaf.eps") {
                assert!(r.is_ok(), "{r:?}");
                assert!(cache.has_preview(uid));
            } else {
                assert!(r.unwrap_err().contains("pratinjau tersemat"));
            }
        }
        // Browser-undecodable uploads: TIFF bytes, EPS bytes, and garbage.
        let mut tiff = std::io::Cursor::new(Vec::new());
        gradient(300, 200, true).write_to(&mut tiff, image::ImageFormat::Tiff).unwrap();
        assert!(cache.store_source("t0001", &tiff.into_inner()).is_ok());
        assert!(cache.store_source("e0001", &xmp_eps(&gradient(256, 200, true))).is_ok());
        // Empty PostScript: Ghostscript (if installed) renders nothing and there is no thumbnail.
        assert!(cache.store_source("g0001", b"%!PS-Adobe-3.0 EPSF-3.0").unwrap_err().contains("pratinjau tersemat"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn cache_preview_thumb_analysis_and_gc() {
        let d = tmpdir("cache");
        let cache = Cache::new(&d);
        let src = d.join("big.png");
        gradient(2000, 1000, false).save(&src).unwrap();
        let info = cache.store_from_file("f0001", &src).unwrap();
        assert_eq!(info.dhash.len(), 16);
        assert!(cache.has_preview("f0001"));
        let prev = image::open(d.join("previews/f0001.jpg")).unwrap();
        assert_eq!(prev.dimensions(), (1024, 512));
        let small = image::load_from_memory(&cache.analysis_jpeg("f0001", 768).unwrap()).unwrap();
        assert_eq!(small.dimensions(), (768, 384));
        let thumb = image::load_from_memory(&cache.thumb("f0001").unwrap()).unwrap();
        assert_eq!(thumb.width(), 240);
        assert!(cache.thumb("../x").is_err());
        assert_eq!(cache.gc(&Default::default()), 2);
        assert!(!cache.has_preview("f0001"));
        let _ = std::fs::remove_dir_all(d);
    }

    #[test]
    fn dhash_separates_different_images_and_matches_resized() {
        let a = gradient(300, 200, false);
        let b = gradient(150, 100, false);
        let c = gradient(300, 200, true);
        assert!((dhash(&a) ^ dhash(&b)).count_ones() <= 6);
        assert!((dhash(&a) ^ dhash(&c)).count_ones() > 30);
    }

    #[test]
    fn upload_rejects_non_images() {
        let d = tmpdir("upload");
        let cache = Cache::new(&d);
        assert!(cache.store_upload("abcd", b"<html>").is_err());
        let _ = std::fs::remove_dir_all(d);
    }
}
