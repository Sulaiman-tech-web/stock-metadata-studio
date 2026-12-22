//! Preview images: decode, resize, JPEG encode and perceptual hash. Shared by the desktop cache
//! (`library.rs`) and the web version, so both produce identical previews and dHashes.

use image::{DynamicImage, GenericImageView, imageops::FilterType};

/// Long side of the stored preview (the AI receives this or a smaller copy).
pub const PREVIEW_PX: u32 = 1024;
/// Long side of queue thumbnails.
pub const THUMB_PX: u32 = 240;

// Facts only: the UI adds what to do (companion JPG, Ghostscript) based on what is available.
pub const NO_VECTOR_PREVIEW: &str = "File EPS/AI ini tidak punya pratinjau tersemat.";

/// PostScript (EPS), DOS EPS binary header, or PDF (modern .ai files).
pub fn is_vector_bytes(b: &[u8]) -> bool {
    b.starts_with(b"%!PS") || b.starts_with(&[0xC5, 0xD0, 0xD3, 0xC6]) || b.starts_with(b"%PDF")
}

/// EPS/AI: full render through `render` when one is available (Ghostscript on desktop), else
/// the thumbnail embedded in the file. Returns the image and where it came from.
pub fn vector_preview(bytes: &[u8], render: Option<impl FnOnce() -> Result<DynamicImage, String>>) -> Result<(DynamicImage, &'static str), String> {
    let render_err = match render {
        Some(f) => match f() {
            Ok(img) => return Ok((img, "ghostscript")),
            Err(e) => Some(e),
        },
        None => None,
    };
    match crate::thumbnail::extract(bytes) {
        Some(img) => Ok((img, "embedded")),
        None => Err(match render_err {
            Some(e) => format!("{e} File juga tidak punya pratinjau tersemat."),
            None => NO_VECTOR_PREVIEW.to_string(),
        }),
    }
}

/// Raster decode (JPEG/PNG/WEBP/TIFF/GIF/BMP); PostScript/PDF bytes go through `vector_preview`.
pub fn decode_any(bytes: &[u8], render: Option<impl FnOnce() -> Result<DynamicImage, String>>) -> Result<(DynamicImage, &'static str), String> {
    if is_vector_bytes(bytes) {
        return vector_preview(bytes, render);
    }
    image::load_from_memory(bytes).map(|img| (img, "image")).map_err(|e| format!("Format gambar tidak bisa dibaca: {e}"))
}

pub fn fit(img: &DynamicImage, max_px: u32) -> DynamicImage {
    let (w, h) = img.dimensions();
    if w.max(h) <= max_px {
        return img.clone();
    }
    // Triangle is ~3x faster than Lanczos3 and visually equivalent at preview sizes.
    img.resize(max_px, max_px, FilterType::Triangle)
}

pub fn encode_jpeg(img: &DynamicImage, quality: u8) -> Result<Vec<u8>, String> {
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

/// A stored preview: the 1024 px JPEG, its 240 px thumbnail and dHash.
pub struct Prepared {
    pub preview: Vec<u8>,
    pub thumb: Vec<u8>,
    pub dhash: String,
    pub width: u32,
    pub height: u32,
}

/// Everything the UI stores for one asset, from any decoded image.
pub fn prepare(img: &DynamicImage) -> Result<Prepared, String> {
    let preview = fit(img, PREVIEW_PX);
    let (width, height) = img.dimensions();
    Ok(Prepared { preview: encode_jpeg(&preview, 85)?, thumb: encode_jpeg(&fit(&preview, THUMB_PX), 78)?, dhash: dhash_hex(&preview), width, height })
}

/// JPEG for the AI request, at most `max_px` on the long side (the stored preview when it fits).
pub fn analysis_jpeg(preview_jpeg: &[u8], max_px: u32) -> Option<Vec<u8>> {
    if max_px >= PREVIEW_PX {
        return Some(preview_jpeg.to_vec());
    }
    let img = image::load_from_memory(preview_jpeg).ok()?;
    encode_jpeg(&fit(&img, max_px), 82).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn gradient(w: u32, h: u32, flip: bool) -> DynamicImage {
        DynamicImage::ImageRgb8(image::RgbImage::from_fn(w, h, |x, _| {
            let v = (x * 255 / w) as u8;
            image::Rgb([if flip { 255 - v } else { v }; 3])
        }))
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
    fn prepare_sizes_and_analysis_copy() {
        let p = prepare(&gradient(2000, 1000, false)).unwrap();
        assert_eq!((p.width, p.height), (2000, 1000));
        assert_eq!(image::load_from_memory(&p.preview).unwrap().dimensions(), (1024, 512));
        assert_eq!(image::load_from_memory(&p.thumb).unwrap().width(), 240);
        assert_eq!(p.dhash.len(), 16);
        let small = image::load_from_memory(&analysis_jpeg(&p.preview, 768).unwrap()).unwrap();
        assert_eq!(small.dimensions(), (768, 384));
        assert_eq!(analysis_jpeg(&p.preview, 1024).unwrap(), p.preview);
    }

    #[test]
    fn vector_without_renderer_or_thumbnail_explains() {
        let none: Option<fn() -> Result<DynamicImage, String>> = None;
        assert_eq!(decode_any(b"%!PS-Adobe-3.0 EPSF-3.0", none).unwrap_err(), NO_VECTOR_PREVIEW);
        let failing = Some(|| Err::<DynamicImage, String>("gs gagal.".into()));
        assert!(decode_any(b"%PDF-1.6", failing).unwrap_err().starts_with("gs gagal."));
    }
}
