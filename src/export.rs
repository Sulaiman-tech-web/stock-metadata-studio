//! Platform CSV writers. Built server-side so quoting/escaping is tested in one place.

use crate::models::{category_name, valid_category};
use serde::Deserialize;

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(default)]
pub struct ExportItem {
    pub filename: String,
    pub title: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub category_id: u8,
    /// Adobe Stock: comma-separated release names already uploaded to the contributor portal.
    pub releases: String,
    /// Freepik: prompt used for AI-generated content.
    pub prompt: String,
    /// Freepik: AI model/tool used (e.g. "Midjourney 7").
    pub ai_model: String,
}

#[derive(Debug, Deserialize)]
pub struct ExportRequest {
    pub format: String,
    pub items: Vec<ExportItem>,
    /// Vecteezy: "pro" | "free"
    #[serde(default)]
    pub vecteezy_license: String,
}

#[derive(Debug)]
pub struct CsvFile {
    pub filename: &'static str,
    pub body: String,
}

/// RFC 4180 quoting, with a configurable delimiter. Also neutralises spreadsheet formula
/// injection (cells starting with = + - @) for the Excel-oriented generic export.
fn field(value: &str, delim: char, excel_safe: bool) -> String {
    let mut v = value.replace(['\r', '\n'], " ");
    if excel_safe && v.starts_with(['=', '+', '-', '@']) {
        v.insert(0, '\'');
    }
    if v.contains(delim) || v.contains('"') || v.starts_with(' ') || v.ends_with(' ') {
        format!("\"{}\"", v.replace('"', "\"\""))
    } else {
        v
    }
}

fn row(values: &[&str], delim: char, excel_safe: bool) -> String {
    values
        .iter()
        .map(|v| field(v, delim, excel_safe))
        .collect::<Vec<_>>()
        .join(&delim.to_string())
}

pub fn build(req: &ExportRequest) -> Result<CsvFile, String> {
    if req.items.is_empty() {
        return Err("Tidak ada metadata yang bisa diekspor.".into());
    }
    let platform = req.format.as_str() != "generic";
    if platform {
        let missing: Vec<String> = req
            .items
            .iter()
            .enumerate()
            .filter(|(_, it)| it.filename.trim().is_empty())
            .map(|(i, _)| (i + 1).to_string())
            .collect();
        if !missing.is_empty() {
            return Err(format!(
                "Filename wajib diisi untuk CSV platform (baris: {}). Platform mencocokkan metadata dengan file lewat nama file.",
                missing.join(", ")
            ));
        }
    }

    let mut lines: Vec<String> = Vec::with_capacity(req.items.len() + 1);
    let file = match req.format.as_str() {
        "adobe" => {
            lines.push("Filename,Title,Keywords,Category,Releases".into());
            for it in &req.items {
                let cat = valid_category(it.category_id).to_string();
                lines.push(row(&[it.filename.trim(), &it.title, &it.keywords.join(", "), &cat, &it.releases], ',', false));
            }
            "adobe_stock_metadata.csv"
        }
        "freepik" => {
            lines.push("Filename;Title;Keywords;Prompt;Model".into());
            for it in &req.items {
                lines.push(row(&[it.filename.trim(), &it.title, &it.keywords.join(","), &it.prompt, &it.ai_model], ';', false));
            }
            "freepik_metadata.csv"
        }
        "vecteezy" => {
            let license = if req.vecteezy_license == "free" { "free" } else { "pro" };
            lines.push("Filename,Title,Description,Keywords,License".into());
            for it in &req.items {
                lines.push(row(&[it.filename.trim(), &it.title, &it.description, &it.keywords.join(","), license], ',', false));
            }
            "vecteezy_metadata.csv"
        }
        "generic" => {
            lines.push("Filename,Title,Description,Keywords,Keyword Count,Category ID,Category".into());
            for it in &req.items {
                let cat = valid_category(it.category_id);
                lines.push(row(
                    &[
                        it.filename.trim(),
                        &it.title,
                        &it.description,
                        &it.keywords.join(", "),
                        &it.keywords.len().to_string(),
                        &cat.to_string(),
                        category_name(cat),
                    ],
                    ',',
                    true,
                ));
            }
            "stock_metadata_all.csv"
        }
        other => return Err(format!("Format ekspor tidak dikenal: {other}")),
    };

    let mut body = lines.join("\n");
    body.push('\n');
    if req.format == "generic" {
        // BOM only for the Excel export: platform importers may reject a BOM-prefixed header.
        body.insert(0, '\u{feff}');
    }
    Ok(CsvFile { filename: file, body })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item() -> ExportItem {
        ExportItem {
            filename: "sunset.jpg".into(),
            title: "Sunset over \"calm\" sea, Bali".into(),
            description: "desc".into(),
            keywords: vec!["sunset".into(), "sea".into()],
            category_id: 11,
            ..Default::default()
        }
    }

    #[test]
    fn adobe_header_quoting_and_no_bom() {
        let f = build(&ExportRequest { format: "adobe".into(), items: vec![item()], vecteezy_license: String::new() }).unwrap();
        let mut lines = f.body.lines();
        assert_eq!(lines.next().unwrap(), "Filename,Title,Keywords,Category,Releases");
        assert_eq!(lines.next().unwrap(), "sunset.jpg,\"Sunset over \"\"calm\"\" sea, Bali\",\"sunset, sea\",11,");
        assert!(!f.body.starts_with('\u{feff}'));
    }

    #[test]
    fn freepik_uses_semicolons() {
        let f = build(&ExportRequest { format: "freepik".into(), items: vec![item()], vecteezy_license: String::new() }).unwrap();
        assert!(f.body.starts_with("Filename;Title;Keywords;Prompt;Model\n"));
        assert!(f.body.contains("sunset.jpg;Sunset over \"\"calm\"\" sea, Bali;sunset,sea;;") || f.body.contains("sunset.jpg;\"Sunset over \"\"calm\"\" sea, Bali\";sunset,sea;;"));
    }

    #[test]
    fn platform_export_requires_filename() {
        let mut it = item();
        it.filename = " ".into();
        let err = build(&ExportRequest { format: "vecteezy".into(), items: vec![it], vecteezy_license: "free".into() }).unwrap_err();
        assert!(err.contains("baris: 1"));
    }

    #[test]
    fn generic_neutralises_formulas_and_has_bom() {
        let mut it = item();
        it.title = "=HYPERLINK(\"x\")".into();
        let f = build(&ExportRequest { format: "generic".into(), items: vec![it], vecteezy_license: String::new() }).unwrap();
        assert!(f.body.starts_with('\u{feff}'));
        assert!(f.body.contains("'=HYPERLINK"));
    }
}
