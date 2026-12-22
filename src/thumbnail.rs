//! Embedded previews inside vector files, so an EPS/AI without a companion JPG still gives the
//! AI something to look at. No PostScript/PDF rendering (that would need Ghostscript); instead:
//!
//! * XMP thumbnail (`<xmpGImg:image>` base64 JPEG) written by Illustrator into EPS and AI files.
//! * DOS EPS binary header (`C5 D0 D3 C6`) with an embedded TIFF preview.
//!
//! The largest decodable candidate wins. Every offset and length is bounds-checked.

use base64::engine::{general_purpose::GeneralPurpose, DecodePaddingMode, GeneralPurposeConfig};
use base64::{alphabet, Engine};
use image::DynamicImage;

/// Some writers drop the trailing `=` padding.
const LENIENT_B64: GeneralPurpose = GeneralPurpose::new(&alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent));

/// Smallest side worth sending to a vision model; tiny icons are worse than text-only.
const MIN_SIDE: u32 = 48;
const MAX_XMP_B64: usize = 16 * 1024 * 1024;

/// Best embedded preview in `bytes`, or `None` when the file carries none.
pub fn extract(bytes: &[u8]) -> Option<DynamicImage> {
    let mut best: Option<DynamicImage> = None;
    let mut consider = |img: DynamicImage| {
        if img.width().min(img.height()) < MIN_SIDE {
            return;
        }
        let area = |i: &DynamicImage| u64::from(i.width()) * u64::from(i.height());
        if best.as_ref().is_none_or(|b| area(&img) > area(b)) {
            best = Some(img);
        }
    };
    if let Some(img) = dos_eps_tiff(bytes) {
        consider(img);
    }
    for img in xmp_thumbnails(bytes) {
        consider(img);
    }
    best
}

fn le_u32(b: &[u8], at: usize) -> Option<usize> {
    let s = b.get(at..at + 4)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]) as usize)
}

/// DOS EPS header: magic, PS offset/len, WMF offset/len, TIFF offset/len, checksum.
fn dos_eps_tiff(b: &[u8]) -> Option<DynamicImage> {
    if b.get(..4)? != [0xC5, 0xD0, 0xD3, 0xC6] {
        return None;
    }
    let (start, len) = (le_u32(b, 20)?, le_u32(b, 24)?);
    if start == 0 || len == 0 {
        return None;
    }
    let tiff = b.get(start..start.checked_add(len)?)?;
    image::load_from_memory_with_format(tiff, image::ImageFormat::Tiff).ok()
}

fn find(hay: &[u8], needle: &[u8], from: usize) -> Option<usize> {
    hay.get(from..)?.windows(needle.len()).position(|w| w == needle).map(|p| p + from)
}

/// All `<xmpGImg:image>…</xmpGImg:image>` payloads. Illustrator escapes line breaks inside the
/// base64 as `&#xA;`; whitespace and entities are stripped before decoding.
fn xmp_thumbnails(b: &[u8]) -> Vec<DynamicImage> {
    const OPEN: &[u8] = b"<xmpGImg:image>";
    const CLOSE: &[u8] = b"</xmpGImg:image>";
    let mut out = Vec::new();
    let mut pos = 0;
    while out.len() < 8 {
        let Some(s) = find(b, OPEN, pos) else { break };
        let start = s + OPEN.len();
        let Some(e) = find(b, CLOSE, start) else { break };
        pos = e + CLOSE.len();
        if e - start > MAX_XMP_B64 {
            continue;
        }
        let raw = String::from_utf8_lossy(&b[start..e]).replace("&#xA;", "").replace("&#xD;", "").replace("&#10;", "").replace("&#13;", "");
        let clean: String = raw.chars().filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '=')).collect();
        if let Ok(jpeg) = LENIENT_B64.decode(clean.as_bytes())
            && let Ok(img) = image::load_from_memory(&jpeg)
        {
            out.push(img);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{ImageFormat, RgbImage};
    use std::io::Cursor;

    fn encoded(w: u32, h: u32, fmt: ImageFormat) -> Vec<u8> {
        let img = DynamicImage::ImageRgb8(RgbImage::from_pixel(w, h, image::Rgb([200, 40, 40])));
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, fmt).unwrap();
        buf.into_inner()
    }

    /// Illustrator-style XMP thumbnail with `&#xA;` line breaks inside the base64.
    fn illustrator_xmp(w: u32, h: u32) -> Vec<u8> {
        let b64 = base64::engine::general_purpose::STANDARD.encode(encoded(w, h, ImageFormat::Jpeg));
        let wrapped: Vec<String> = b64.as_bytes().chunks(76).map(|c| String::from_utf8_lossy(c).into_owned()).collect();
        format!(
            "%!PS-Adobe-3.1 EPSF-3.0\n%ADO_DSC_Encoding: Windows Roman\n<x:xmpmeta><xmpGImg:width>{w}</xmpGImg:width><xmpGImg:format>JPEG</xmpGImg:format>\n<xmpGImg:image>{}</xmpGImg:image></x:xmpmeta>\n%%EOF",
            wrapped.join("&#xA;")
        )
        .into_bytes()
    }

    #[test]
    fn reads_illustrator_xmp_thumbnail() {
        let img = extract(&illustrator_xmp(256, 180)).expect("thumbnail");
        assert_eq!((img.width(), img.height()), (256, 180));
    }

    #[test]
    fn reads_dos_eps_tiff_preview_and_prefers_larger() {
        let ps = illustrator_xmp(100, 80);
        let tiff = encoded(300, 200, ImageFormat::Tiff);
        let mut f = vec![0xC5, 0xD0, 0xD3, 0xC6];
        let ps_start = 30u32;
        let tiff_start = ps_start + ps.len() as u32;
        for v in [ps_start, ps.len() as u32, 0, 0, tiff_start, tiff.len() as u32] {
            f.extend_from_slice(&v.to_le_bytes());
        }
        f.extend_from_slice(&[0xFF, 0xFF]);
        f.extend_from_slice(&ps);
        f.extend_from_slice(&tiff);
        let img = extract(&f).expect("preview");
        assert_eq!((img.width(), img.height()), (300, 200));
    }

    #[test]
    fn rejects_garbage_and_bad_offsets() {
        assert!(extract(b"%!PS-Adobe-3.0 EPSF-3.0\nno preview here").is_none());
        assert!(extract(b"<xmpGImg:image>!!!not base64</xmpGImg:image>").is_none());
        let mut f = vec![0xC5, 0xD0, 0xD3, 0xC6];
        for v in [30u32, 10, 0, 0, u32::MAX - 2, 100] {
            f.extend_from_slice(&v.to_le_bytes());
        }
        assert!(extract(&f).is_none());
        // Too small to be useful.
        assert!(extract(&illustrator_xmp(16, 16)).is_none());
    }
}
