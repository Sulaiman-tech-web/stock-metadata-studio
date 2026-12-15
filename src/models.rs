//! Shared request/response types, Adobe Stock categories and output sanitising.

use serde::{Deserialize, Serialize};

/// Hard platform cap (Adobe Stock: 49 keywords; Freepik/Vecteezy accept fewer or equal).
pub const MAX_KEYWORDS: usize = 49;
/// Adobe Stock hard limit for titles. The *recommended* length is configurable (default 70).
pub const HARD_TITLE_LIMIT: usize = 200;
/// Description cap (Vecteezy / generic). Adobe Stock does not use descriptions.
pub const DESCRIPTION_LIMIT: usize = 200;

/// Adobe Stock category IDs as used in the bulk-upload CSV `Category` column.
pub const ADOBE_CATEGORIES: [(u8, &str, &str); 21] = [
    (1, "Animals", "Hewan"),
    (2, "Buildings and Architecture", "Bangunan dan Arsitektur"),
    (3, "Business", "Bisnis"),
    (4, "Drinks", "Minuman"),
    (5, "The Environment", "Lingkungan"),
    (6, "States of Mind", "Kondisi Pikiran"),
    (7, "Food", "Makanan"),
    (8, "Graphic Resources", "Sumber Daya Grafis"),
    (9, "Hobbies and Leisure", "Hobi dan Rekreasi"),
    (10, "Industry", "Industri"),
    (11, "Landscapes", "Lanskap"),
    (12, "Lifestyle", "Gaya Hidup"),
    (13, "People", "Orang"),
    (14, "Plants and Flowers", "Tanaman dan Bunga"),
    (15, "Culture and Religion", "Budaya dan Agama"),
    (16, "Science", "Sains"),
    (17, "Social Issues", "Isu Sosial"),
    (18, "Sports", "Olahraga"),
    (19, "Technology", "Teknologi"),
    (20, "Transport", "Transportasi"),
    (21, "Travel", "Perjalanan"),
];

pub fn category_name(id: u8) -> &'static str {
    ADOBE_CATEGORIES
        .iter()
        .find(|(cid, _, _)| *cid == id)
        .map(|(_, en, _)| *en)
        .unwrap_or("Graphic Resources")
}

pub fn valid_category(id: u8) -> u8 {
    if (1..=21).contains(&id) { id } else { 8 }
}

#[derive(Debug, Deserialize, Clone, Default)]
#[serde(default)]
pub struct Options {
    /// "en" | "id"
    pub language: String,
    /// "photo" | "vector" | "illustration" | "video" | "3d"
    pub asset_type: String,
    pub style: String,
    pub background: String,
    pub orientation: String,
    pub extra_keywords: String,
    pub keyword_target: usize,
    pub title_max: usize,
    pub ai_generated: bool,
}

impl Options {
    pub fn is_id(&self) -> bool {
        self.language.eq_ignore_ascii_case("id")
    }
    pub fn keyword_target(&self) -> usize {
        match self.keyword_target {
            0 => 45,
            n => n.clamp(5, MAX_KEYWORDS),
        }
    }
    pub fn title_max(&self) -> usize {
        match self.title_max {
            0 => 70,
            n => n.clamp(30, HARD_TITLE_LIMIT),
        }
    }
    pub fn asset_type(&self) -> &str {
        match self.asset_type.as_str() {
            "photo" | "vector" | "illustration" | "video" | "3d" => self.asset_type.as_str(),
            _ => "photo",
        }
    }
    pub fn extra_keyword_list(&self) -> Vec<String> {
        self.extra_keywords
            .split([',', ';', '\n'])
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect()
    }
}

/// Tokens billed by the provider for one asset (all attempts, including retries).
#[derive(Debug, Serialize, Clone, Copy, Default, PartialEq)]
pub struct Usage {
    pub input_tokens: u64,
    pub output_tokens: u64,
}

impl Usage {
    pub fn add(&mut self, other: Usage) {
        self.input_tokens += other.input_tokens;
        self.output_tokens += other.output_tokens;
    }
}

#[derive(Debug, Serialize, Clone)]
pub struct Metadata {
    pub title: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub category_id: u8,
    pub category: String,
    /// "local" | "gemini" | "openai" | "anthropic"
    pub engine: String,
    pub model: String,
    pub warnings: Vec<String>,
    pub usage: Usage,
}

/// Brand / trademark terms that commonly cause stock rejections. Deliberately excludes
/// ambiguous words such as "apple", "amazon", "windows", "jaguar".
const TRADEMARK_TERMS: &[&str] = &[
    "nike", "adidas", "puma shoes", "iphone", "ipad", "macbook", "airpods", "samsung", "galaxy s",
    "coca cola", "cocacola", "pepsi", "disney", "marvel", "pixar", "pokemon", "pikachu", "lego",
    "barbie", "starbucks", "mcdonalds", "mcdonald s", "kfc", "instagram", "facebook", "tiktok",
    "youtube", "whatsapp", "twitter", "google", "microsoft", "android", "tesla", "bmw",
    "mercedes", "ferrari", "porsche", "lamborghini", "toyota", "honda", "louis vuitton", "gucci",
    "chanel", "rolex", "playstation", "xbox", "nintendo", "mickey mouse", "hello kitty",
    "star wars", "harry potter", "netflix", "spotify", "chatgpt", "openai", "midjourney",
    "stable diffusion", "dall e", "photoshop", "illustrator", "canon", "nikon", "sony",
];

/// Lowercase, collapse whitespace, strip anything that is not alphanumeric.
pub fn norm(value: &str) -> String {
    value
        .chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn contains_phrase(haystack_norm: &str, needle_norm: &str) -> bool {
    if needle_norm.is_empty() {
        return false;
    }
    let h = format!(" {haystack_norm} ");
    h.contains(&format!(" {needle_norm} "))
}

pub fn trademark_hit(value: &str) -> Option<&'static str> {
    let n = norm(value);
    TRADEMARK_TERMS.iter().copied().find(|t| contains_phrase(&n, t))
}

fn collapse_ws(value: &str) -> String {
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Cut at a word boundary without adding an ellipsis (stock titles must not end in "...").
pub fn cut_words(value: &str, max_chars: usize) -> (String, bool) {
    let value = collapse_ws(value);
    if value.chars().count() <= max_chars {
        return (value, false);
    }
    let cut: String = value.chars().take(max_chars).collect();
    let trimmed = match cut.rfind(' ') {
        Some(idx) if idx > max_chars / 2 => cut[..idx].to_string(),
        _ => cut,
    };
    let trimmed = trimmed
        .trim_end_matches(|c: char| c == ',' || c == ';' || c == ':' || c == '-' || c.is_whitespace())
        .to_string();
    // Do not leave a dangling connector word at the end.
    let dangling = ["and", "with", "on", "in", "of", "for", "the", "a", "an", "at", "to", "dan", "dengan", "di", "untuk", "yang", "pada"];
    let mut words: Vec<&str> = trimmed.split(' ').collect();
    while words.len() > 1 && dangling.contains(&words.last().unwrap().to_lowercase().as_str()) {
        words.pop();
    }
    (words.join(" ").trim_end_matches([',', ';']).to_string(), true)
}

fn first_upper(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(f) => f.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

/// Normalise a raw draft (from AI or the local engine) into platform-safe metadata.
/// Complexity: O(k²) on keyword count k ≤ ~100 for dedup — negligible.
pub fn sanitize(
    title: &str,
    description: &str,
    keywords: Vec<String>,
    category_id: u8,
    options: &Options,
    engine: &str,
    model: &str,
    mut warnings: Vec<String>,
) -> Metadata {
    let id = options.is_id();

    // Title
    let clean_title = collapse_ws(title.trim().trim_matches(['"', '\'', '`']))
        .trim_end_matches('.')
        .to_string();
    let (mut final_title, cut) = cut_words(&first_upper(&clean_title), options.title_max());
    if cut {
        warnings.push(if id {
            format!("Judul dipotong agar ≤ {} karakter.", options.title_max())
        } else {
            format!("Title trimmed to ≤ {} characters.", options.title_max())
        });
    }
    if let Some(tm) = trademark_hit(&final_title) {
        warnings.push(if id {
            format!("Judul mengandung merek dagang \"{tm}\" — hapus kecuali aset editorial.")
        } else {
            format!("Title contains trademark \"{tm}\" — remove unless the asset is editorial.")
        });
    }
    if final_title.is_empty() {
        final_title = "Untitled".into();
    }

    // Description
    let (final_description, _) = cut_words(description.trim(), DESCRIPTION_LIMIT);

    // Keywords: extra keywords from the user go first (they know their asset best).
    let mut merged: Vec<String> = options.extra_keyword_list();
    merged.extend(keywords);

    let mut out: Vec<String> = Vec::new();
    let mut seen: Vec<String> = Vec::new();
    let mut removed_tm: Vec<String> = Vec::new();
    for raw in merged {
        let kw = collapse_ws(raw.trim().trim_matches(|c: char| c == '"' || c == '\'' || c == '#' || c == '.' || c == ',' || c == ';'))
            .to_lowercase();
        if kw.is_empty() || kw.chars().count() > 50 || kw.chars().all(|c| c.is_ascii_digit() || c.is_whitespace()) {
            continue;
        }
        let key = norm(&kw);
        if key.is_empty() || seen.contains(&key) {
            continue;
        }
        if trademark_hit(&kw).is_some() {
            removed_tm.push(kw);
            continue;
        }
        seen.push(key);
        out.push(kw);
    }
    if !removed_tm.is_empty() {
        warnings.push(if id {
            format!("Keyword merek dagang dihapus: {}.", removed_tm.join(", "))
        } else {
            format!("Removed trademark keywords: {}.", removed_tm.join(", "))
        });
    }
    out.truncate(options.keyword_target());
    if out.len() < 15 {
        warnings.push(if id {
            format!("Hanya {} keyword. Tambahkan keyword relevan (disarankan ≥ 25).", out.len())
        } else {
            format!("Only {} keywords. Add relevant ones (25+ recommended).", out.len())
        });
    }

    let category_id = valid_category(category_id);
    Metadata {
        title: final_title,
        description: final_description,
        keywords: out,
        category_id,
        category: category_name(category_id).to_string(),
        engine: engine.to_string(),
        model: model.to_string(),
        warnings,
        usage: Usage::default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts() -> Options {
        Options { language: "en".into(), keyword_target: 49, title_max: 70, ..Default::default() }
    }

    #[test]
    fn cut_words_never_adds_ellipsis_and_respects_limit() {
        let (t, cut) = cut_words("A very long sample subject title that should be shortened because it is much longer than seventy characters", 70);
        assert!(cut);
        assert!(t.chars().count() <= 70);
        assert!(!t.ends_with("..."));
        assert!(!t.ends_with(" than"));
    }

    #[test]
    fn sanitize_dedupes_lowercases_and_strips_trademarks() {
        let m = sanitize(
            "Blue sky.",
            "desc",
            vec!["Blue Sky".into(), "blue sky".into(), "Nike shoes".into(), "cloud".into(), "123".into()],
            99,
            &opts(),
            "local",
            "",
            vec![],
        );
        assert_eq!(m.title, "Blue sky");
        assert_eq!(m.keywords, vec!["blue sky", "cloud"]);
        assert_eq!(m.category_id, 8);
        assert!(m.warnings.iter().any(|w| w.contains("nike")));
    }

    #[test]
    fn extra_keywords_are_placed_first() {
        let mut o = opts();
        o.extra_keywords = "copy space, Bali".into();
        let m = sanitize("t", "d", vec!["beach".into()], 21, &o, "local", "", vec![]);
        assert_eq!(&m.keywords[..3], &["copy space", "bali", "beach"]);
    }

    #[test]
    fn ambiguous_words_are_not_flagged() {
        assert!(trademark_hit("red apple fruit").is_none());
        assert!(trademark_hit("amazon rainforest").is_none());
        assert!(trademark_hit("google search").is_some());
    }

    #[test]
    fn keyword_target_is_clamped() {
        let mut o = opts();
        o.keyword_target = 500;
        assert_eq!(o.keyword_target(), 49);
        o.keyword_target = 0;
        assert_eq!(o.keyword_target(), 45);
    }
}
