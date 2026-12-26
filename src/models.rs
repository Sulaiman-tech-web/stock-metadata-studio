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
    /// From the contributor's sales reports: titles to learn the wording from, and keywords of
    /// assets that sell above their average. Empty when the feature is off.
    pub best_titles: Vec<String>,
    pub best_keywords: Vec<String>,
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

/// Generic, searchable stand-ins for brands whose product category is unambiguous.
/// Brands not listed here are simply removed (e.g. "Nike running shoes" → "Running shoes").
const TRADEMARK_GENERIC: &[(&str, &str, &str)] = &[
    // (term, English, Indonesian)
    ("iphone", "smartphone", "ponsel pintar"),
    ("ipad", "tablet", "tablet"),
    ("macbook", "laptop", "laptop"),
    ("airpods", "wireless earbuds", "earbuds nirkabel"),
    ("coca cola", "cola", "minuman cola"),
    ("cocacola", "cola", "minuman cola"),
    ("pepsi", "cola", "minuman cola"),
    ("lego", "toy bricks", "mainan balok"),
    ("playstation", "game console", "konsol game"),
    ("xbox", "game console", "konsol game"),
    ("instagram", "social media", "media sosial"),
    ("facebook", "social media", "media sosial"),
    ("tiktok", "social media", "media sosial"),
    ("twitter", "social media", "media sosial"),
    ("whatsapp", "messaging app", "aplikasi pesan"),
    ("rolex", "luxury watch", "jam tangan mewah"),
];

/// Remove every trademark term from free text (title/description), replacing it with a
/// generic word where one is known. Original casing and punctuation of the rest is kept.
/// Returns the cleaned text and the terms that were found (in order, unique).
///
/// Complexity: O(w · t) for w words and t ≈ 60 terms — trivial for titles ≤ 200 chars.
pub fn strip_trademarks(text: &str, id: bool) -> (String, Vec<&'static str>) {
    // Word spans = maximal alphanumeric runs, matching how `norm` tokenises.
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut start: Option<usize> = None;
    for (i, c) in text.char_indices() {
        match (c.is_alphanumeric(), start) {
            (true, None) => start = Some(i),
            (false, Some(s)) => {
                spans.push((s, i));
                start = None;
            }
            _ => {}
        }
    }
    if let Some(s) = start {
        spans.push((s, text.len()));
    }
    let words: Vec<String> = spans.iter().map(|&(s, e)| text[s..e].to_lowercase()).collect();

    // Longest terms first so "coca cola" wins over a hypothetical "coca".
    let mut terms: Vec<(&'static str, Vec<&'static str>)> =
        TRADEMARK_TERMS.iter().map(|t| (*t, t.split(' ').collect())).collect();
    terms.sort_by_key(|(_, w)| std::cmp::Reverse(w.len()));

    let mut out = String::with_capacity(text.len());
    let mut found: Vec<&'static str> = Vec::new();
    let mut cursor = 0; // byte offset in `text` already copied
    let mut i = 0;
    while i < words.len() {
        let hit = terms.iter().find(|(_, tw)| {
            i + tw.len() <= words.len() && tw.iter().zip(&words[i..]).all(|(a, b)| *a == b.as_str())
        });
        let Some((term, tw)) = hit else {
            i += 1;
            continue;
        };
        let mut last = i + tw.len() - 1;
        // Swallow a possessive "'s" / "’s" (Nike's → nothing).
        if last + 1 < words.len() && words[last + 1] == "s" {
            let gap = &text[spans[last].1..spans[last + 1].0];
            if gap == "'" || gap == "’" {
                last += 1;
            }
        }
        out.push_str(&text[cursor..spans[i].0]);
        if let Some(&(_, en, idn)) = TRADEMARK_GENERIC.iter().find(|(t, _, _)| t == term) {
            let generic = if id { idn } else { en };
            if !id {
                fix_article(&mut out, generic);
            }
            out.push_str(generic);
        }
        cursor = spans[last].1;
        if !found.contains(term) {
            found.push(term);
        }
        i = last + 1;
    }
    if found.is_empty() {
        return (text.to_string(), found);
    }
    out.push_str(&text[cursor..]);
    (tidy_after_removal(&out), found)
}

/// "an iPhone" → "a smartphone": make an English article right before `out`'s end agree with
/// the word about to be appended. Only touches the article adjacent to the replacement.
fn fix_article(out: &mut String, next: &str) {
    let body = out.trim_end();
    let ws = out.len() - body.len();
    if ws == 0 {
        return;
    }
    let word_start = body.rfind(|c: char| !c.is_alphanumeric()).map_or(0, |i| i + 1);
    let article = &body[word_start..];
    let vowel = next.chars().next().is_some_and(|c| "aeiouAEIOU".contains(c));
    let fixed = match (article, vowel) {
        ("a", true) => "an",
        ("A", true) => "An",
        ("an", false) => "a",
        ("An", false) => "A",
        _ => return,
    };
    let tail = out[body.len()..].to_string();
    out.truncate(word_start);
    out.push_str(fixed);
    out.push_str(&tail);
}

/// Repair spacing/punctuation left behind after words were cut out of a sentence:
/// "Running shoes , smartphone" → "Running shoes, smartphone"; drops connectors left
/// dangling at either end ("with", "dan", …) and duplicate words ("cola cola").
fn tidy_after_removal(value: &str) -> String {
    const CONNECTORS: &[&str] = &["and", "with", "on", "in", "of", "for", "the", "a", "an", "at", "to", "by", "from", "dan", "dengan", "di", "untuk", "yang", "pada", "dari"];
    let mut words: Vec<String> = Vec::new();
    for w in value.split_whitespace() {
        let is_punct = w.chars().all(|c| matches!(c, ',' | ';' | ':' | '.' | '!' | '?'));
        if is_punct {
            // Attach to the previous word instead of floating; skip if nothing precedes.
            if let Some(prev) = words.last_mut()
                && !prev.ends_with([',', ';', ':', '.', '!', '?'])
            {
                prev.push_str(w);
            }
            continue;
        }
        if words.last().is_some_and(|p| p.trim_end_matches([',', ';', ':']).eq_ignore_ascii_case(w)) {
            continue;
        }
        words.push(w.to_string());
    }
    let bare = |w: &String| w.trim_matches(|c: char| !c.is_alphanumeric()).to_lowercase();
    while words.first().is_some_and(|w| CONNECTORS.contains(&bare(w).as_str())) {
        words.remove(0);
    }
    while words.last().is_some_and(|w| CONNECTORS.contains(&bare(w).as_str())) {
        words.pop();
    }
    let joined = words.join(" ");
    joined
        .trim_start_matches(|c: char| !c.is_alphanumeric())
        .trim_end_matches([',', ';', ':', '-', ' '])
        .to_string()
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
    // Brands in title/description are the #1 reason for commercial rejections, so they are
    // removed rather than merely flagged. Editorial contributors can re-type them in the editor
    // (manual edits are not re-sanitised).
    let (clean_title, tm_title) = strip_trademarks(&clean_title, id);
    let (description, tm_desc) = strip_trademarks(description, id);
    let mut tm_text: Vec<&str> = tm_title;
    for t in tm_desc {
        if !tm_text.contains(&t) {
            tm_text.push(t);
        }
    }
    if !tm_text.is_empty() {
        let list = tm_text.join(", ");
        warnings.push(if id {
            format!("Merek dagang dihapus dari judul/deskripsi: {list}. Ketik ulang manual hanya untuk aset editorial.")
        } else {
            format!("Trademarks removed from title/description: {list}. Re-type them manually only for editorial assets.")
        });
    }
    let (mut final_title, cut) = cut_words(&first_upper(&clean_title), options.title_max());
    if cut {
        warnings.push(if id {
            format!("Judul dipotong agar ≤ {} karakter.", options.title_max())
        } else {
            format!("Title trimmed to ≤ {} characters.", options.title_max())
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
        // "nike shoes" → "shoes", "iphone" → "smartphone"; a bare brand disappears.
        let kw = if trademark_hit(&kw).is_some() {
            let (rest, _) = strip_trademarks(&kw, id);
            removed_tm.push(kw);
            let rest = rest.to_lowercase();
            if rest.is_empty() {
                continue;
            }
            rest
        } else {
            kw
        };
        let key = norm(&kw);
        if key.is_empty() || seen.contains(&key) {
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
        // The brand is cut out of the phrase, the generic remainder is kept.
        assert_eq!(m.keywords, vec!["blue sky", "shoes", "cloud"]);
        assert_eq!(m.category_id, 8);
        assert!(m.warnings.iter().any(|w| w.contains("nike")));
    }

    #[test]
    fn trademarks_are_removed_from_title_and_description() {
        let m = sanitize(
            "Nike running shoes on wooden floor, iphone nearby",
            "Photo of Nike's running shoes with an iPhone.",
            vec!["iphone".into(), "Coca-Cola".into(), "running shoes".into()],
            12,
            &opts(),
            "local",
            "",
            vec![],
        );
        assert_eq!(m.title, "Running shoes on wooden floor, smartphone nearby");
        assert_eq!(m.description, "Photo of running shoes with a smartphone.");
        assert!(trademark_hit(&m.title).is_none() && trademark_hit(&m.description).is_none());
        assert_eq!(m.keywords, vec!["smartphone", "cola", "running shoes"]);
        let w = m.warnings.iter().find(|w| w.contains("title/description")).expect("warning");
        assert!(w.contains("nike") && w.contains("iphone"), "{w}");
    }

    #[test]
    fn strip_trademarks_tidies_leftovers() {
        assert_eq!(strip_trademarks("Disney castle with fireworks", false).0, "castle with fireworks");
        assert_eq!(strip_trademarks("Fireworks over the castle, Disney", false).0, "Fireworks over the castle");
        assert_eq!(strip_trademarks("Kids playing with Lego", false).0, "Kids playing with toy bricks");
        assert_eq!(strip_trademarks("Botol coca cola dingin", true).0, "Botol minuman cola dingin");
        // Untouched text is returned byte-for-byte, and substrings are not matched.
        assert_eq!(strip_trademarks("Sonya's legacy, a nikel coin", false), ("Sonya's legacy, a nikel coin".to_string(), vec![]));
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
