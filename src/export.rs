//! Platform CSV writers. Built server-side so quoting/escaping is tested in one place.

use crate::models::{category_name, valid_category};
use crate::platforms::shutterstock_category;
use serde::Deserialize;

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(default)]
pub struct ExportItem {
    pub filename: String,
    pub title: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub category_id: u8,
    /// "photo" | "vector" | "illustration" | "video" | "3d"
    pub kind: String,
    /// Adobe Stock: comma-separated release names already uploaded to the contributor portal.
    pub releases: String,
    /// Freepik: prompt used for AI-generated content.
    pub prompt: String,
    /// Freepik: AI model/tool used (e.g. "Midjourney 7").
    pub ai_model: String,
}

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(default)]
pub struct CustomColumn {
    pub header: String,
    /// Template with {tokens}, e.g. "{title}" or "{keywords}".
    pub value: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct ExportRequest {
    pub format: String,
    pub items: Vec<ExportItem>,
    /// Vecteezy: "pro" | "free"
    pub vecteezy_license: String,
    /// format = "custom"
    pub custom_columns: Vec<CustomColumn>,
    pub custom_delimiter: String,
    pub custom_bom: bool,
}

#[derive(Debug)]
pub struct CsvFile {
    pub filename: String,
    pub body: String,
}

/// RFC 4180 quoting, with a configurable delimiter. Also neutralises spreadsheet formula
/// injection (cells starting with = + - @) for the Excel-oriented exports.
fn field(value: &str, delim: char, excel_safe: bool) -> String {
    let mut v = value.replace(['\r', '\n'], " ");
    if excel_safe && v.starts_with(['=', '+', '-', '@']) {
        v.insert(0, '\'');
    }
    if v.contains(delim) || v.contains('"') || v.starts_with(' ') || v.ends_with(' ') { format!("\"{}\"", v.replace('"', "\"\"")) } else { v }
}

fn row<S: AsRef<str>>(values: &[S], delim: char, excel_safe: bool) -> String {
    values.iter().map(|v| field(v.as_ref(), delim, excel_safe)).collect::<Vec<_>>().join(&delim.to_string())
}

fn is_illustration(kind: &str) -> bool {
    matches!(kind, "vector" | "illustration" | "3d")
}

/// Expand {tokens} in a custom column template. Unknown tokens are left as typed.
fn expand(template: &str, it: &ExportItem) -> String {
    let cat = valid_category(it.category_id);
    let mut out = String::with_capacity(template.len() + 64);
    let mut rest = template;
    while let Some(start) = rest.find('{') {
        out.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find('}') else {
            out.push_str(&rest[start..]);
            return out;
        };
        let token = &after[..end];
        let value: Option<String> = match token {
            "filename" => Some(it.filename.trim().to_string()),
            "title" => Some(it.title.clone()),
            "description" => Some(it.description.clone()),
            "description_or_title" => Some(if it.description.trim().is_empty() { it.title.clone() } else { it.description.clone() }),
            "keywords" => Some(it.keywords.join(",")),
            "keywords_space" => Some(it.keywords.join(", ")),
            "keywords_semicolon" => Some(it.keywords.join(";")),
            "keyword_count" => Some(it.keywords.len().to_string()),
            "category_id" => Some(cat.to_string()),
            "category" => Some(category_name(cat).to_string()),
            "shutterstock_category" => Some(shutterstock_category(cat).to_string()),
            "kind" => Some(it.kind.clone()),
            "releases" => Some(it.releases.clone()),
            "prompt" => Some(it.prompt.clone()),
            "model" => Some(it.ai_model.clone()),
            _ => None,
        };
        match value {
            Some(v) => out.push_str(&v),
            None => out.push_str(&rest[start..start + end + 2]),
        }
        rest = &after[end + 1..];
    }
    out.push_str(rest);
    out
}

pub fn build(req: &ExportRequest) -> Result<CsvFile, String> {
    if req.items.is_empty() {
        return Err("Tidak ada metadata yang bisa diekspor.".into());
    }
    if req.format != "generic" {
        let missing: Vec<String> = req.items.iter().enumerate().filter(|(_, it)| it.filename.trim().is_empty()).map(|(i, _)| (i + 1).to_string()).collect();
        if !missing.is_empty() {
            return Err(format!("Filename wajib diisi untuk CSV platform (baris: {}). Platform mencocokkan metadata dengan file lewat nama file.", missing.join(", ")));
        }
    }

    let mut lines: Vec<String> = Vec::with_capacity(req.items.len() + 1);
    let mut bom = false;
    let file = match req.format.as_str() {
        "adobe" => {
            lines.push("Filename,Title,Keywords,Category,Releases".into());
            for it in &req.items {
                let cat = valid_category(it.category_id).to_string();
                lines.push(row(&[it.filename.trim(), &it.title, &it.keywords.join(", "), &cat, &it.releases], ',', false));
            }
            "adobe_stock_metadata.csv".to_string()
        }
        "shutterstock" => {
            lines.push("Filename,Description,Keywords,Categories,Editorial,Mature content,illustration".into());
            for it in &req.items {
                let cat = shutterstock_category(valid_category(it.category_id));
                let illus = if is_illustration(&it.kind) { "yes" } else { "no" };
                lines.push(row(&[it.filename.trim(), &it.title, &it.keywords.join(","), cat, "no", "no", illus], ',', false));
            }
            "shutterstock_metadata.csv".to_string()
        }
        "freepik" => {
            lines.push("Filename;Title;Keywords;Prompt;Model".into());
            for it in &req.items {
                lines.push(row(&[it.filename.trim(), &it.title, &it.keywords.join(","), &it.prompt, &it.ai_model], ';', false));
            }
            "freepik_metadata.csv".to_string()
        }
        "vecteezy" => {
            let license = if req.vecteezy_license == "free" { "free" } else { "pro" };
            lines.push("Filename,Title,Description,Keywords,License".into());
            for it in &req.items {
                lines.push(row(&[it.filename.trim(), &it.title, &it.description, &it.keywords.join(","), license], ',', false));
            }
            "vecteezy_metadata.csv".to_string()
        }
        "dreamstime" => {
            lines.push("Filename,Image Name,Description,Category 1,Category 2,Category 3,keywords,Free,W-EL,P-EL,SR-EL,SR-Price,Editorial,MR doc Ids,Pr Docs".into());
            for it in &req.items {
                let desc = if it.description.trim().is_empty() { &it.title } else { &it.description };
                lines.push(row(&[it.filename.trim(), &it.title, desc, "", "", "", &it.keywords.join(","), "0", "1", "1", "0", "", "0", "", ""], ',', false));
            }
            "dreamstime_metadata.csv".to_string()
        }
        "123rf" => {
            lines.push("oldfilename,123rf_filename,description,keywords,country".into());
            for it in &req.items {
                lines.push(row(&[it.filename.trim(), "", &it.title, &it.keywords.join(","), ""], ',', false));
            }
            "123rf_metadata.csv".to_string()
        }
        "pond5" => {
            lines.push("originalfilename,title,description,keywords,location,price".into());
            for it in &req.items {
                let desc = if it.description.trim().is_empty() { &it.title } else { &it.description };
                lines.push(row(&[it.filename.trim(), &it.title, desc, &it.keywords.join(","), "", ""], ',', false));
            }
            "pond5_metadata.csv".to_string()
        }
        "generic" => {
            bom = true;
            lines.push("Filename,Title,Description,Keywords,Keyword Count,Category ID,Category".into());
            for it in &req.items {
                let cat = valid_category(it.category_id);
                lines.push(row(&[it.filename.trim(), &it.title, &it.description, &it.keywords.join(", "), &it.keywords.len().to_string(), &cat.to_string(), category_name(cat)], ',', true));
            }
            "stock_metadata_all.csv".to_string()
        }
        "custom" => {
            let cols: Vec<&CustomColumn> = req.custom_columns.iter().filter(|c| !c.header.trim().is_empty()).collect();
            if cols.is_empty() {
                return Err("Template kustom belum punya kolom. Tulis satu kolom per baris: Header = {token}.".into());
            }
            if cols.len() > 60 {
                return Err("Template kustom maksimal 60 kolom.".into());
            }
            let delim = match req.custom_delimiter.as_str() {
                ";" => ';',
                "\t" | "tab" => '\t',
                _ => ',',
            };
            bom = req.custom_bom;
            let headers: Vec<&str> = cols.iter().map(|c| c.header.trim()).collect();
            lines.push(row(&headers, delim, false));
            for it in &req.items {
                let values: Vec<String> = cols.iter().map(|c| expand(&c.value, it)).collect();
                lines.push(row(&values, delim, bom));
            }
            "custom_metadata.csv".to_string()
        }
        "istock" => return Err("iStock/Getty tidak memakai CSV. Pakai Mode Folder lalu \"Tulis ke file\" (IPTC/XMP).".into()),
        other => return Err(format!("Format ekspor tidak dikenal: {other}")),
    };

    let mut body = lines.join("\n");
    body.push('\n');
    if bom {
        // BOM only for Excel-oriented exports: platform importers may reject a BOM-prefixed header.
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
            kind: "photo".into(),
            ..Default::default()
        }
    }

    fn req(format: &str, items: Vec<ExportItem>) -> ExportRequest {
        ExportRequest { format: format.into(), items, ..Default::default() }
    }

    #[test]
    fn adobe_header_quoting_and_no_bom() {
        let f = build(&req("adobe", vec![item()])).unwrap();
        let mut lines = f.body.lines();
        assert_eq!(lines.next().unwrap(), "Filename,Title,Keywords,Category,Releases");
        assert_eq!(lines.next().unwrap(), "sunset.jpg,\"Sunset over \"\"calm\"\" sea, Bali\",\"sunset, sea\",11,");
        assert!(!f.body.starts_with('\u{feff}'));
    }

    #[test]
    fn freepik_uses_semicolons() {
        let f = build(&req("freepik", vec![item()])).unwrap();
        assert!(f.body.starts_with("Filename;Title;Keywords;Prompt;Model\n"));
        assert!(f.body.contains("sunset.jpg;\"Sunset over \"\"calm\"\" sea, Bali\";sunset,sea;;"));
    }

    #[test]
    fn platform_export_requires_filename() {
        let mut it = item();
        it.filename = " ".into();
        let err = build(&req("vecteezy", vec![it])).unwrap_err();
        assert!(err.contains("baris: 1"));
    }

    #[test]
    fn generic_neutralises_formulas_and_has_bom() {
        let mut it = item();
        it.title = "=HYPERLINK(\"x\")".into();
        let f = build(&req("generic", vec![it])).unwrap();
        assert!(f.body.starts_with('\u{feff}'));
        assert!(f.body.contains("'=HYPERLINK"));
    }

    #[test]
    fn shutterstock_maps_category_and_illustration_flag() {
        let mut it = item();
        it.kind = "vector".into();
        let f = build(&req("shutterstock", vec![it])).unwrap();
        let line = f.body.lines().nth(1).unwrap();
        assert!(line.ends_with(",\"sunset,sea\",Nature,no,no,yes"), "{line}");
    }

    #[test]
    fn dreamstime_falls_back_to_title_for_description() {
        let mut it = item();
        it.description.clear();
        let f = build(&req("dreamstime", vec![it])).unwrap();
        let line = f.body.lines().nth(1).unwrap();
        assert_eq!(line.matches("Sunset over").count(), 2);
        // Image Name, Description and keywords each contain one quoted comma.
        assert_eq!(f.body.lines().next().unwrap().split(',').count(), line.split(',').count() - 3);
    }

    #[test]
    fn rf123_and_pond5_headers() {
        assert!(build(&req("123rf", vec![item()])).unwrap().body.starts_with("oldfilename,123rf_filename,description,keywords,country\n"));
        assert!(build(&req("pond5", vec![item()])).unwrap().body.starts_with("originalfilename,title,description,keywords,location,price\n"));
        assert!(build(&req("istock", vec![item()])).is_err());
    }

    #[test]
    fn custom_template_expands_tokens() {
        let mut r = req("custom", vec![item()]);
        r.custom_delimiter = ";".into();
        r.custom_columns = vec![
            CustomColumn { header: "File".into(), value: "{filename}".into() },
            CustomColumn { header: "Tags".into(), value: "{keywords_semicolon}".into() },
            CustomColumn { header: "Cat".into(), value: "{category_id}-{category} {unknown}".into() },
        ];
        let f = build(&r).unwrap();
        assert_eq!(f.body, "File;Tags;Cat\nsunset.jpg;\"sunset;sea\";11-Landscapes {unknown}\n");
        r.custom_columns.clear();
        assert!(build(&r).is_err());
    }

    #[test]
    fn expand_handles_unclosed_brace() {
        assert_eq!(expand("a {title", &item()), "a {title");
    }
}
