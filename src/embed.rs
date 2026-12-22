//! Embed title/description/keywords into image files (IPTC-IIM + XMP), and read them back.
//!
//! Stock portals (Adobe Stock, Shutterstock, iStock/Getty ESP, Dreamstime…) read embedded
//! metadata on upload, so a correctly tagged JPEG needs no CSV at all.
//!
//! Safety rules — this code rewrites the user's originals:
//! * Only metadata segments are touched. JPEG entropy-coded data (from SOS on) and every other
//!   segment (EXIF, ICC, Adobe APP14…) are copied byte-for-byte, in order.
//! * Existing XMP is merged, not replaced: only dc:title, dc:description, dc:subject and
//!   photoshop:Headline are swapped out, so creator/rights/Lightroom data survive.
//! * Existing IPTC datasets other than the ones we own are kept (when charset-compatible).
//! * The new bytes are re-parsed and verified before the file is atomically replaced; the
//!   write is aborted if the file changed on disk in the meantime.

use std::path::Path;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct EmbeddedMeta {
    pub title: String,
    pub description: String,
    pub keywords: Vec<String>,
}

const XMP_SIG: &[u8] = b"http://ns.adobe.com/xap/1.0/\0";
const XMP_EXT_SIG: &[u8] = b"http://ns.adobe.com/xmp/extension/\0";
const PS_SIG: &[u8] = b"Photoshop 3.0\0";
const EXIF_SIG: &[u8] = b"Exif\0";
const PNG_SIG: &[u8] = b"\x89PNG\r\n\x1a\n";
const PNG_XMP_KEY: &[u8] = b"XML:com.adobe.xmp";
const MAX_SEGMENT_PAYLOAD: usize = 65533;

/// Supported for writing: JPEG and PNG (by extension; content is validated on parse).
pub fn can_embed(path: &Path) -> bool {
    matches!(path.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(), Some("jpg" | "jpeg" | "png"))
}

// ------------------------------------------------------------------ XML helpers

fn xml_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // XML 1.0 forbids most control characters.
            c if (c as u32) < 0x20 && !matches!(c, '\t' | '\n' | '\r') => out.push(' '),
            c => out.push(c),
        }
    }
    out
}

fn xml_unescape(s: &str) -> String {
    s.replace("&lt;", "<").replace("&gt;", ">").replace("&quot;", "\"").replace("&apos;", "'").replace("&#xA;", "\n").replace("&amp;", "&")
}

fn our_description(meta: &EmbeddedMeta) -> String {
    let desc = if meta.description.trim().is_empty() { &meta.title } else { &meta.description };
    let mut s = String::new();
    s.push_str("<rdf:Description rdf:about=\"\" xmlns:dc=\"http://purl.org/dc/elements/1.1/\" xmlns:photoshop=\"http://ns.adobe.com/photoshop/1.0/\">");
    s.push_str(&format!("<dc:title><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:title>", xml_escape(meta.title.trim())));
    s.push_str(&format!("<dc:description><rdf:Alt><rdf:li xml:lang=\"x-default\">{}</rdf:li></rdf:Alt></dc:description>", xml_escape(desc.trim())));
    s.push_str("<dc:subject><rdf:Bag>");
    for k in meta.keywords.iter().map(|k| k.trim()).filter(|k| !k.is_empty()) {
        s.push_str(&format!("<rdf:li>{}</rdf:li>", xml_escape(k)));
    }
    s.push_str("</rdf:Bag></dc:subject>");
    s.push_str(&format!("<photoshop:Headline>{}</photoshop:Headline>", xml_escape(meta.title.trim())));
    s.push_str("</rdf:Description>");
    s
}

fn wrap_packet(rdf_inner: &str) -> String {
    format!(
        "<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n<x:xmpmeta xmlns:x=\"adobe:ns:meta/\" x:xmptk=\"Stock Metadata Studio\"><rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">{rdf_inner}</rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>"
    )
}

/// Remove `<tag ...>...</tag>` and `<tag .../>` occurrences (the tag never nests in XMP).
fn remove_element(xml: &str, tag: &str) -> String {
    let open = format!("<{tag}");
    let close = format!("</{tag}>");
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(pos) = rest.find(&open) {
        // Make sure we matched the whole tag name ("<dc:title" must not match "<dc:titles").
        let after = &rest[pos + open.len()..];
        if !after.starts_with(|c: char| c == '>' || c == '/' || c.is_whitespace()) {
            out.push_str(&rest[..pos + open.len()]);
            rest = after;
            continue;
        }
        out.push_str(&rest[..pos]);
        let Some(gt) = after.find('>') else {
            return xml.to_string();
        };
        if after[..gt].ends_with('/') {
            rest = &after[gt + 1..];
        } else if let Some(end) = after.find(&close) {
            rest = &after[end + close.len()..];
        } else {
            return xml.to_string(); // malformed: leave untouched, caller falls back
        }
    }
    out.push_str(rest);
    out
}

/// Remove attribute form `prefix:Name="..."` (only simple properties can appear this way).
fn remove_attribute(xml: &str, attr: &str) -> String {
    let mut out = xml.to_string();
    for quote in ['"', '\''] {
        let needle = format!(" {attr}={quote}");
        while let Some(pos) = out.find(&needle) {
            let start_val = pos + needle.len();
            match out[start_val..].find(quote) {
                Some(end) => out.replace_range(pos..start_val + end + 1, ""),
                None => break,
            }
        }
    }
    out
}

/// Merge our fields into an existing XMP packet. Falls back to a fresh packet if the old one
/// cannot be understood. Returns (packet, merged_existing).
pub fn build_xmp(existing: Option<&str>, meta: &EmbeddedMeta) -> (String, bool) {
    let ours = our_description(meta);
    if let Some(old) = existing
        && let (Some(rdf_start), Some(rdf_end)) = (old.find("<rdf:RDF"), old.rfind("</rdf:RDF>"))
        && let Some(gt) = old[rdf_start..].find('>').map(|g| rdf_start + g + 1)
        && gt <= rdf_end
    {
        {
            {
                {
                    let mut inner = old[gt..rdf_end].to_string();
                    for tag in ["dc:title", "dc:description", "dc:subject", "photoshop:Headline"] {
                        inner = remove_element(&inner, tag);
                        inner = remove_attribute(&inner, tag);
                    }
                    // Drop Description elements that became empty after removal.
                    inner = inner.replace("<rdf:Description rdf:about=\"\"/>", "");
                    let rdf_open = &old[rdf_start..gt];
                    let xmpmeta_open = old[..rdf_start].rfind("<x:xmpmeta").map(|p| &old[p..rdf_start]).unwrap_or("<x:xmpmeta xmlns:x=\"adobe:ns:meta/\">");
                    let packet = format!("<?xpacket begin=\"\u{feff}\" id=\"W5M0MpCehiHzreSzNTczkc9d\"?>\n{xmpmeta_open}{rdf_open}{inner}{ours}</rdf:RDF></x:xmpmeta>\n<?xpacket end=\"w\"?>");
                    return (packet, true);
                }
            }
        }
    }
    (wrap_packet(&ours), false)
}

fn between<'a>(s: &'a str, start: &str, end: &str) -> Option<&'a str> {
    let a = s.find(start)? + start.len();
    let b = s[a..].find(end)? + a;
    Some(&s[a..b])
}

/// Text of every `<rdf:li ...>value</rdf:li>` inside a container.
fn li_values(container: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut rest = container;
    while let Some(p) = rest.find("<rdf:li") {
        let after = &rest[p + 7..];
        let Some(gt) = after.find('>') else { break };
        if after[..gt].ends_with('/') {
            rest = &after[gt + 1..];
            continue;
        }
        let body = &after[gt + 1..];
        let Some(end) = body.find("</rdf:li>") else {
            break;
        };
        let v = xml_unescape(body[..end].trim());
        if !v.is_empty() {
            out.push(v);
        }
        rest = &body[end + 9..];
    }
    out
}

fn attr_value(xml: &str, attr: &str) -> Option<String> {
    for q in ['"', '\''] {
        if let Some(v) = between(xml, &format!(" {attr}={q}"), &q.to_string()) {
            return Some(xml_unescape(v));
        }
    }
    None
}

pub fn parse_xmp(xmp: &str) -> EmbeddedMeta {
    let title = between(xmp, "<dc:title", "</dc:title>")
        .and_then(|c| li_values(c).into_iter().next())
        .or_else(|| between(xmp, "<photoshop:Headline>", "</photoshop:Headline>").map(xml_unescape))
        .or_else(|| attr_value(xmp, "photoshop:Headline"))
        .unwrap_or_default();
    let description = between(xmp, "<dc:description", "</dc:description>").and_then(|c| li_values(c).into_iter().next()).unwrap_or_default();
    let keywords = between(xmp, "<dc:subject", "</dc:subject>").map(li_values).unwrap_or_default();
    EmbeddedMeta { title, description, keywords }
}

// ------------------------------------------------------------------ IPTC-IIM

/// IIM datasets we write: 1:90 charset, 2:00 version, 2:05 object name, 2:25 keywords,
/// 2:105 headline, 2:120 caption.
const OWNED_DATASETS: &[(u8, u8)] = &[(1, 90), (2, 0), (2, 5), (2, 25), (2, 105), (2, 120)];

fn push_dataset(out: &mut Vec<u8>, record: u8, dataset: u8, value: &[u8]) {
    let len = value.len().min(0x7fff);
    out.extend_from_slice(&[0x1c, record, dataset, (len >> 8) as u8, (len & 0xff) as u8]);
    out.extend_from_slice(&value[..len]);
}

/// Truncate to at most `max` bytes without splitting a UTF-8 character.
fn utf8_prefix(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = max;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    &s[..end]
}

/// Parse IIM into (record, dataset, value) triples. None if malformed.
fn parse_iim(data: &[u8]) -> Option<Vec<(u8, u8, Vec<u8>)>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i < data.len() {
        if data[i] != 0x1c {
            // Trailing padding (zeros) is common; anything else is corrupt.
            return if data[i..].iter().all(|b| *b == 0) { Some(out) } else { None };
        }
        if i + 5 > data.len() {
            return None;
        }
        let (rec, ds) = (data[i + 1], data[i + 2]);
        let raw_len = u16::from_be_bytes([data[i + 3], data[i + 4]]) as usize;
        i += 5;
        let len = if raw_len & 0x8000 != 0 {
            let n = raw_len & 0x7fff;
            if n == 0 || n > 4 || i + n > data.len() {
                return None;
            }
            let l = data[i..i + n].iter().fold(0usize, |acc, b| (acc << 8) | *b as usize);
            i += n;
            l
        } else {
            raw_len
        };
        if i + len > data.len() {
            return None;
        }
        out.push((rec, ds, data[i..i + len].to_vec()));
        i += len;
    }
    Some(out)
}

fn build_iim(existing: Option<&[u8]>, meta: &EmbeddedMeta) -> Vec<u8> {
    let mut kept: Vec<(u8, u8, Vec<u8>)> = Vec::new();
    if let Some(datasets) = existing.and_then(parse_iim) {
        let was_utf8 = datasets.iter().any(|(r, d, v)| *r == 1 && *d == 90 && v.as_slice() == b"\x1b%G");
        kept = datasets
            .into_iter()
            .filter(|(r, d, _)| *r == 2 && !OWNED_DATASETS.contains(&(*r, *d)))
            // Without a UTF-8 marker old values may be Latin-1; keep them only if plain ASCII.
            .filter(|(_, _, v)| was_utf8 || v.is_ascii())
            .collect();
    }
    let title = meta.title.trim();
    let caption = if meta.description.trim().is_empty() { title } else { meta.description.trim() };
    let mut out = Vec::new();
    push_dataset(&mut out, 1, 90, b"\x1b%G"); // UTF-8
    push_dataset(&mut out, 2, 0, &[0, 4]);
    push_dataset(&mut out, 2, 5, utf8_prefix(title, 64).as_bytes());
    for k in meta.keywords.iter().map(|k| k.trim()).filter(|k| !k.is_empty()) {
        push_dataset(&mut out, 2, 25, utf8_prefix(k, 64).as_bytes());
    }
    push_dataset(&mut out, 2, 105, utf8_prefix(title, 256).as_bytes());
    push_dataset(&mut out, 2, 120, utf8_prefix(caption, 2000).as_bytes());
    for (r, d, v) in kept {
        push_dataset(&mut out, r, d, &v);
    }
    out
}

fn iim_meta(data: &[u8]) -> EmbeddedMeta {
    let mut m = EmbeddedMeta::default();
    let text = |v: &[u8]| String::from_utf8_lossy(v).trim().to_string();
    for (r, d, v) in parse_iim(data).unwrap_or_default() {
        match (r, d) {
            (2, 5) if m.title.is_empty() => m.title = text(&v),
            (2, 105) => m.title = text(&v), // headline holds the untruncated title
            (2, 120) => m.description = text(&v),
            (2, 25) => m.keywords.push(text(&v)),
            _ => {}
        }
    }
    m
}

// ------------------------------------------------------------------ Photoshop IRB (APP13)

/// (resource id, padded pascal name, data)
type IrbBlock = (u16, Vec<u8>, Vec<u8>);

/// Image resource blocks as (id, name_bytes_incl_padding, data).
fn parse_irb(data: &[u8]) -> Option<Vec<IrbBlock>> {
    let mut out = Vec::new();
    let mut i = 0;
    while i + 4 <= data.len() {
        if &data[i..i + 4] != b"8BIM" {
            return if data[i..].iter().all(|b| *b == 0) { Some(out) } else { None };
        }
        i += 4;
        if i + 3 > data.len() {
            return None;
        }
        let id = u16::from_be_bytes([data[i], data[i + 1]]);
        i += 2;
        let name_len = data[i] as usize;
        let name_total = (1 + name_len + 1) & !1; // pascal string padded to even length
        if i + name_total + 4 > data.len() {
            return None;
        }
        let name = data[i..i + name_total].to_vec();
        i += name_total;
        let size = u32::from_be_bytes([data[i], data[i + 1], data[i + 2], data[i + 3]]) as usize;
        i += 4;
        if i + size > data.len() {
            return None;
        }
        out.push((id, name, data[i..i + size].to_vec()));
        i += size + (size & 1);
    }
    Some(out)
}

fn build_irb(blocks: &[IrbBlock]) -> Vec<u8> {
    let mut out = Vec::new();
    for (id, name, data) in blocks {
        out.extend_from_slice(b"8BIM");
        out.extend_from_slice(&id.to_be_bytes());
        if name.is_empty() {
            out.extend_from_slice(&[0, 0])
        } else {
            out.extend_from_slice(name)
        }
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(data);
        if data.len() % 2 == 1 {
            out.push(0);
        }
    }
    out
}

// ------------------------------------------------------------------ JPEG

struct Segment<'a> {
    marker: u8,
    /// Payload after the 2-byte length.
    data: &'a [u8],
}

/// Split a JPEG into header segments and the raw tail starting at SOS (or EOI).
fn parse_jpeg(bytes: &[u8]) -> Result<(Vec<Segment<'_>>, &[u8]), String> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err("Bukan file JPEG yang valid.".into());
    }
    let mut segs = Vec::new();
    let mut i = 2;
    loop {
        if i >= bytes.len() {
            return Err("JPEG terpotong (tidak ada data gambar).".into());
        }
        if bytes[i] != 0xFF {
            return Err(format!("Struktur JPEG rusak di byte {i}."));
        }
        let mut m = i + 1;
        while m < bytes.len() && bytes[m] == 0xFF {
            m += 1; // fill bytes
        }
        if m >= bytes.len() {
            return Err("JPEG terpotong.".into());
        }
        let marker = bytes[m];
        if marker == 0xDA || marker == 0xD9 {
            return Ok((segs, &bytes[i..]));
        }
        if marker == 0x01 || (0xD0..=0xD7).contains(&marker) {
            i = m + 1; // standalone marker without length
            continue;
        }
        if m + 3 > bytes.len() {
            return Err("JPEG terpotong.".into());
        }
        let len = u16::from_be_bytes([bytes[m + 1], bytes[m + 2]]) as usize;
        if len < 2 || m + 1 + len > bytes.len() {
            return Err("Panjang segmen JPEG tidak valid.".into());
        }
        segs.push(Segment { marker, data: &bytes[m + 3..m + 1 + len] });
        i = m + 1 + len;
    }
}

fn push_segment(out: &mut Vec<u8>, marker: u8, data: &[u8]) -> Result<(), String> {
    if data.len() > MAX_SEGMENT_PAYLOAD {
        return Err("Metadata terlalu besar untuk satu segmen JPEG (64 KB).".into());
    }
    out.extend_from_slice(&[0xFF, marker]);
    out.extend_from_slice(&((data.len() + 2) as u16).to_be_bytes());
    out.extend_from_slice(data);
    Ok(())
}

pub fn read_jpeg(bytes: &[u8]) -> Option<EmbeddedMeta> {
    let (segs, _) = parse_jpeg(bytes).ok()?;
    let mut meta = EmbeddedMeta::default();
    for s in &segs {
        if s.marker == 0xE1 && s.data.starts_with(XMP_SIG) {
            meta = parse_xmp(&String::from_utf8_lossy(&s.data[XMP_SIG.len()..]));
        }
    }
    if meta.title.is_empty() && meta.keywords.is_empty() {
        let ps: Vec<u8> = segs.iter().filter(|s| s.marker == 0xED && s.data.starts_with(PS_SIG)).flat_map(|s| s.data[PS_SIG.len()..].to_vec()).collect();
        if let Some(blocks) = parse_irb(&ps)
            && let Some((_, _, iim)) = blocks.iter().find(|(id, _, _)| *id == 0x0404)
        {
            meta = iim_meta(iim);
        }
    }
    (!meta.title.is_empty() || !meta.keywords.is_empty()).then_some(meta)
}

/// Returns new JPEG bytes with our metadata; `bytes` is left untouched.
pub fn write_jpeg(bytes: &[u8], meta: &EmbeddedMeta) -> Result<Vec<u8>, String> {
    let (segs, tail) = parse_jpeg(bytes)?;

    let old_xmp = segs.iter().find(|s| s.marker == 0xE1 && s.data.starts_with(XMP_SIG)).map(|s| String::from_utf8_lossy(&s.data[XMP_SIG.len()..]).into_owned());
    let ps_data: Vec<u8> = segs.iter().filter(|s| s.marker == 0xED && s.data.starts_with(PS_SIG)).flat_map(|s| s.data[PS_SIG.len()..].to_vec()).collect();
    let mut blocks = if ps_data.is_empty() { Vec::new() } else { parse_irb(&ps_data).ok_or("Blok Photoshop (APP13) di file ini rusak; file tidak diubah.")? };
    let old_iim = blocks.iter().find(|(id, _, _)| *id == 0x0404).map(|(_, _, d)| d.clone());
    // 0x0425 is an MD5 of the old IPTC block; a stale digest makes readers ignore our IPTC.
    blocks.retain(|(id, _, _)| *id != 0x0404 && *id != 0x0425);
    blocks.insert(0, (0x0404, Vec::new(), build_iim(old_iim.as_deref(), meta)));

    let (xmp, _) = build_xmp(old_xmp.as_deref(), meta);
    let mut xmp_payload = XMP_SIG.to_vec();
    xmp_payload.extend_from_slice(xmp.as_bytes());
    let mut app13 = PS_SIG.to_vec();
    app13.extend_from_slice(&build_irb(&blocks));

    let is_ours = |s: &Segment| (s.marker == 0xE1 && (s.data.starts_with(XMP_SIG) || s.data.starts_with(XMP_EXT_SIG))) || (s.marker == 0xED && s.data.starts_with(PS_SIG));
    // Insert after the leading JFIF (APP0) / EXIF (APP1) run, so those stay first as required.
    let kept: Vec<&Segment> = segs.iter().filter(|s| !is_ours(s)).collect();
    let insert_at = kept.iter().take_while(|s| s.marker == 0xE0 || (s.marker == 0xE1 && s.data.starts_with(EXIF_SIG))).count();

    let mut out = Vec::with_capacity(bytes.len() + xmp_payload.len() + app13.len() + 16);
    out.extend_from_slice(&[0xFF, 0xD8]);
    for (idx, s) in kept.iter().enumerate() {
        if idx == insert_at {
            push_segment(&mut out, 0xE1, &xmp_payload)?;
            push_segment(&mut out, 0xED, &app13)?;
        }
        push_segment(&mut out, s.marker, s.data)?;
    }
    if insert_at == kept.len() {
        push_segment(&mut out, 0xE1, &xmp_payload)?;
        push_segment(&mut out, 0xED, &app13)?;
    }
    out.extend_from_slice(tail);
    Ok(out)
}

// ------------------------------------------------------------------ PNG

/// (chunk type, data, crc)
type PngChunk<'a> = (&'a [u8], &'a [u8], &'a [u8]);

fn png_chunks(bytes: &[u8]) -> Result<Vec<PngChunk<'_>>, String> {
    if !bytes.starts_with(PNG_SIG) {
        return Err("Bukan file PNG yang valid.".into());
    }
    let mut out = Vec::new();
    let mut i = PNG_SIG.len();
    while i + 12 <= bytes.len() {
        let len = u32::from_be_bytes([bytes[i], bytes[i + 1], bytes[i + 2], bytes[i + 3]]) as usize;
        if i + 12 + len > bytes.len() {
            return Err("Chunk PNG terpotong.".into());
        }
        let ty = &bytes[i + 4..i + 8];
        let data = &bytes[i + 8..i + 8 + len];
        let crc = &bytes[i + 8 + len..i + 12 + len];
        out.push((ty, data, crc));
        i += 12 + len;
        if ty == b"IEND" {
            return Ok(out);
        }
    }
    Err("PNG tanpa chunk IEND (terpotong).".into())
}

fn is_xmp_itxt(ty: &[u8], data: &[u8]) -> bool {
    ty == b"iTXt" && data.starts_with(PNG_XMP_KEY) && data.get(PNG_XMP_KEY.len()) == Some(&0)
}

fn itxt_text(data: &[u8]) -> Option<String> {
    // keyword\0 compression_flag compression_method language\0 translated\0 text
    let mut i = PNG_XMP_KEY.len() + 1;
    let (flag, _method) = (*data.get(i)?, *data.get(i + 1)?);
    if flag != 0 {
        return None; // compressed XMP is rare; we do not inflate it
    }
    i += 2;
    i += data[i..].iter().position(|b| *b == 0)? + 1;
    i += data[i..].iter().position(|b| *b == 0)? + 1;
    Some(String::from_utf8_lossy(&data[i..]).into_owned())
}

pub fn read_png(bytes: &[u8]) -> Option<EmbeddedMeta> {
    let chunks = png_chunks(bytes).ok()?;
    let (_, data, _) = chunks.iter().find(|(t, d, _)| is_xmp_itxt(t, d))?;
    let m = parse_xmp(&itxt_text(data)?);
    (!m.title.is_empty() || !m.keywords.is_empty()).then_some(m)
}

pub fn write_png(bytes: &[u8], meta: &EmbeddedMeta) -> Result<Vec<u8>, String> {
    let chunks = png_chunks(bytes)?;
    if chunks.first().map(|c| c.0) != Some(b"IHDR".as_slice()) {
        return Err("PNG tidak diawali IHDR.".into());
    }
    let old = chunks.iter().find(|(t, d, _)| is_xmp_itxt(t, d)).and_then(|(_, d, _)| itxt_text(d));
    let (xmp, _) = build_xmp(old.as_deref(), meta);
    let mut itxt = PNG_XMP_KEY.to_vec();
    itxt.extend_from_slice(&[0, 0, 0, 0, 0]); // null, flag, method, empty lang\0, empty translated\0
    itxt.extend_from_slice(xmp.as_bytes());

    let mut out = Vec::with_capacity(bytes.len() + itxt.len() + 12);
    out.extend_from_slice(PNG_SIG);
    let mut push = |ty: &[u8], data: &[u8], crc: Option<&[u8]>| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(ty);
        out.extend_from_slice(data);
        match crc {
            Some(c) => out.extend_from_slice(c),
            None => {
                let mut h = crc32fast::Hasher::new();
                h.update(ty);
                h.update(data);
                out.extend_from_slice(&h.finalize().to_be_bytes());
            }
        }
    };
    for (idx, (ty, data, crc)) in chunks.iter().enumerate() {
        if is_xmp_itxt(ty, data) {
            continue;
        }
        push(ty, data, Some(crc));
        if idx == 0 {
            push(b"iTXt", &itxt, None);
        }
    }
    Ok(out)
}

// ------------------------------------------------------------------ files

pub fn read_file(path: &Path) -> Option<EmbeddedMeta> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    // Metadata lives in the first segments; 2 MB covers even huge EXIF thumbnails.
    let bytes = read_head(path, 2 * 1024 * 1024).ok()?;
    match ext.as_str() {
        "jpg" | "jpeg" => read_jpeg(&bytes),
        "png" => read_png(&std::fs::read(path).ok()?), // XMP chunk may come after IDAT
        _ => None,
    }
}

fn read_head(path: &Path, max: u64) -> std::io::Result<Vec<u8>> {
    use std::io::Read;
    let mut buf = Vec::new();
    std::fs::File::open(path)?.take(max).read_to_end(&mut buf)?;
    Ok(buf)
}

/// The file with `meta` written into it (JPEG or PNG, by content), verified: the metadata reads
/// back and, for JPEG, the image data is byte-identical. Also used by the web version.
pub fn embed_bytes(bytes: &[u8], meta: &EmbeddedMeta) -> Result<Vec<u8>, String> {
    if meta.title.trim().is_empty() {
        return Err("Judul kosong; tidak ada yang ditulis.".into());
    }
    let is_png = bytes.starts_with(PNG_SIG);
    let out = if is_png { write_png(bytes, meta)? } else { write_jpeg(bytes, meta)? };
    let back = if is_png { read_png(&out) } else { read_jpeg(&out) }.ok_or("Verifikasi gagal: metadata tidak terbaca ulang; file tidak diubah.")?;
    if back.title != meta.title.trim() || back.keywords.len() != meta.keywords.iter().filter(|k| !k.trim().is_empty()).count() {
        return Err("Verifikasi gagal: isi metadata berbeda; file tidak diubah.".into());
    }
    if !is_png {
        let (_, t_old) = parse_jpeg(bytes)?;
        let (_, t_new) = parse_jpeg(&out)?;
        if t_old != t_new {
            return Err("Verifikasi gagal: data gambar berubah; file tidak diubah.".into());
        }
    }
    Ok(out)
}

/// Embedded metadata of JPEG or PNG bytes (by content).
pub fn read_bytes(bytes: &[u8]) -> Option<EmbeddedMeta> {
    if bytes.starts_with(PNG_SIG) { read_png(bytes) } else { read_jpeg(bytes) }
}

/// Write metadata into `path` in place. Verifies the result and aborts if the file changed
/// while we were working. Blocking: call from `spawn_blocking`.
pub fn write_file(path: &Path, meta: &EmbeddedMeta) -> Result<(), String> {
    if meta.title.trim().is_empty() {
        return Err("Judul kosong; tidak ada yang ditulis.".into());
    }
    let before = std::fs::metadata(path).map_err(|e| format!("Tidak bisa membaca file: {e}"))?;
    if before.permissions().readonly() {
        return Err("File bersifat read-only.".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("Tidak bisa membaca file: {e}"))?;
    let out = embed_bytes(&bytes, meta)?;

    let now = std::fs::metadata(path).map_err(|e| e.to_string())?;
    if now.len() != before.len() || now.modified().ok() != before.modified().ok() {
        return Err("File berubah saat sedang diproses; coba lagi.".into());
    }
    crate::storage::write_atomic(path, &out).map_err(|e| format!("Gagal menulis file: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn meta() -> EmbeddedMeta {
        EmbeddedMeta {
            title: "Sunset over calm sea & palm trees in Bali".into(),
            description: "Golden sunset with <silhouettes> of palms.".into(),
            keywords: vec!["sunset".into(), "bali".into(), "pantai indah".into(), "ünïcode".into()],
        }
    }

    fn tiny_jpeg() -> Vec<u8> {
        let img = image::RgbImage::from_fn(16, 12, |x, y| image::Rgb([(x * 15) as u8, (y * 20) as u8, 128]));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Jpeg).unwrap();
        buf.into_inner()
    }

    fn tiny_png() -> Vec<u8> {
        let img = image::RgbImage::from_fn(8, 8, |x, _| image::Rgb([(x * 30) as u8, 0, 0]));
        let mut buf = std::io::Cursor::new(Vec::new());
        img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    /// Insert an EXIF APP1 right after SOI to check it is preserved and stays first.
    fn with_exif(jpeg: &[u8]) -> Vec<u8> {
        let mut out = vec![0xFF, 0xD8];
        push_segment(&mut out, 0xE1, b"Exif\0\0MM\0*fake").unwrap();
        out.extend_from_slice(&jpeg[2..]);
        out
    }

    #[test]
    fn jpeg_roundtrip_preserves_image_and_exif() {
        let src = with_exif(&tiny_jpeg());
        let out = write_jpeg(&src, &meta()).unwrap();
        assert_eq!(read_jpeg(&out).unwrap(), meta());
        image::load_from_memory(&out).expect("still decodes");
        let (segs, tail) = parse_jpeg(&out).unwrap();
        assert!(segs[0].data.starts_with(b"Exif\0"), "EXIF must stay before XMP");
        assert_eq!(tail, parse_jpeg(&src).unwrap().1);
    }

    #[test]
    fn jpeg_rewrite_is_idempotent() {
        let once = write_jpeg(&tiny_jpeg(), &meta()).unwrap();
        let mut m2 = meta();
        m2.title = "Second title".into();
        let twice = write_jpeg(&once, &m2).unwrap();
        let (segs, _) = parse_jpeg(&twice).unwrap();
        assert_eq!(segs.iter().filter(|s| s.marker == 0xE1 && s.data.starts_with(XMP_SIG)).count(), 1);
        assert_eq!(segs.iter().filter(|s| s.marker == 0xED).count(), 1);
        let back = read_jpeg(&twice).unwrap();
        assert_eq!(back.title, "Second title");
        assert_eq!(back.keywords, meta().keywords);
    }

    #[test]
    fn iptc_fallback_and_utf8_truncation() {
        let mut m = meta();
        m.title = "é".repeat(40); // 80 bytes → 2:05 is cut at a char boundary
        let out = write_jpeg(&tiny_jpeg(), &m).unwrap();
        let (segs, _) = parse_jpeg(&out).unwrap();
        let ps = segs.iter().find(|s| s.marker == 0xED).unwrap();
        let blocks = parse_irb(&ps.data[PS_SIG.len()..]).unwrap();
        let iim = &blocks.iter().find(|b| b.0 == 0x0404).unwrap().2;
        let ds = parse_iim(iim).unwrap();
        let name = &ds.iter().find(|d| (d.0, d.1) == (2, 5)).unwrap().2;
        assert_eq!(name.len(), 64);
        assert!(std::str::from_utf8(name).is_ok());
        assert_eq!(iim_meta(iim).title, m.title); // headline keeps the full title
    }

    #[test]
    fn xmp_merge_keeps_foreign_fields() {
        let old = "<?xpacket begin=''?><x:xmpmeta xmlns:x='adobe:ns:meta/'><rdf:RDF xmlns:rdf='http://www.w3.org/1999/02/22-rdf-syntax-ns#'>\
<rdf:Description rdf:about='' xmlns:dc='http://purl.org/dc/elements/1.1/' xmlns:photoshop='http://ns.adobe.com/photoshop/1.0/' photoshop:Headline='old head'>\
<dc:creator><rdf:Seq><rdf:li>Jane</rdf:li></rdf:Seq></dc:creator><dc:title><rdf:Alt><rdf:li xml:lang='x-default'>Old</rdf:li></rdf:Alt></dc:title>\
<dc:subject><rdf:Bag><rdf:li>old</rdf:li></rdf:Bag></dc:subject></rdf:Description></rdf:RDF></x:xmpmeta><?xpacket end='w'?>";
        let (packet, merged) = build_xmp(Some(old), &meta());
        assert!(merged);
        assert!(packet.contains("<rdf:li>Jane</rdf:li>"));
        assert!(!packet.contains(">Old<") && !packet.contains("<rdf:li>old</rdf:li>") && !packet.contains("old head"));
        assert_eq!(parse_xmp(&packet), meta());
        let (fresh, merged) = build_xmp(Some("garbage"), &meta());
        assert!(!merged);
        assert_eq!(parse_xmp(&fresh), meta());
    }

    #[test]
    fn png_roundtrip_and_crc() {
        let out = write_png(&tiny_png(), &meta()).unwrap();
        assert_eq!(read_png(&out).unwrap(), meta());
        image::load_from_memory(&out).expect("PNG still decodes (CRC ok)");
        let again = write_png(&out, &meta()).unwrap();
        assert_eq!(png_chunks(&again).unwrap().iter().filter(|(t, d, _)| is_xmp_itxt(t, d)).count(), 1);
    }

    #[test]
    fn rejects_garbage_and_truncated_files() {
        assert!(write_jpeg(b"not a jpeg", &meta()).is_err());
        let j = tiny_jpeg();
        assert!(write_jpeg(&j[..20], &meta()).is_err());
        assert!(write_png(&tiny_png()[..30], &meta()).is_err());
    }

    #[test]
    fn write_file_in_place() {
        let dir = std::env::temp_dir().join(format!("sms-embed-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("a.jpg");
        std::fs::write(&p, tiny_jpeg()).unwrap();
        write_file(&p, &meta()).unwrap();
        assert_eq!(read_file(&p).unwrap(), meta());
        let mut empty = meta();
        empty.title.clear();
        assert!(write_file(&p, &empty).is_err());
        let _ = std::fs::remove_dir_all(dir);
    }
}
