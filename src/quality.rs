//! Metadata quality checks: per-asset platform rules and cross-asset duplicate detection.
//!
//! Scoring: start at 100, −25 per error, −8 per warning, floor 0. Errors are things a portal
//! rejects or truncates; warnings are things that commonly hurt acceptance or search ranking.

use crate::models::{norm, trademark_hit};
use crate::platforms::{self, Platform};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[derive(Debug, Deserialize, Default, Clone)]
#[serde(default)]
pub struct QcItem {
    pub uid: String,
    pub filename: String,
    pub title: String,
    pub description: String,
    pub keywords: Vec<String>,
    pub category_id: u8,
    pub kind: String,
    /// 64-bit perceptual hash (hex) of the preview, if known.
    pub dhash: String,
}

#[derive(Debug, Deserialize, Default)]
#[serde(default)]
pub struct QcRequest {
    pub platform: String,
    pub items: Vec<QcItem>,
    /// Skip the O(n²) cross-asset pass (used for live checks while editing one asset).
    pub skip_duplicates: bool,
}

#[derive(Debug, Serialize, Clone, PartialEq)]
pub struct Issue {
    /// "error" | "warn"
    pub level: &'static str,
    pub code: &'static str,
    pub message: String,
}

#[derive(Debug, Serialize)]
pub struct QcResult {
    pub uid: String,
    pub score: u8,
    pub issues: Vec<Issue>,
    /// Issues that come from comparing with other assets (kept separate so the UI can merge
    /// a fresh per-asset check with the last full check).
    pub duplicates: Vec<Issue>,
}

#[derive(Debug, Serialize)]
pub struct QcResponse {
    pub platform: &'static str,
    pub results: Vec<QcResult>,
    pub average: u8,
    pub duplicate_pairs: usize,
}

/// Hard cap for the pairwise pass: n²/2 comparisons of ≤49 keywords stays < ~2 s at 5 000.
pub const MAX_DUPLICATE_ITEMS: usize = 5000;
const KEYWORD_JACCARD: f32 = 0.8;
const DHASH_MAX_DISTANCE: u32 = 6;

const SPAM_KEYWORDS: &[&str] = &[
    "stock",
    "stock photo",
    "stock image",
    "photo",
    "image",
    "picture",
    "pic",
    "jpg",
    "jpeg",
    "png",
    "royalty free",
    "free",
    "download",
    "high quality",
    "hd",
    "best",
    "copyright",
    "no copyright",
    "wallpaper hd",
    "ai generated",
];
const STOPWORDS: &[&str] = &[
    "the",
    "and",
    "with",
    "for",
    "from",
    "into",
    "onto",
    "over",
    "under",
    "near",
    "its",
    "his",
    "her",
    "their",
    "this",
    "that",
    "are",
    "was",
    "has",
    "have",
    "while",
    "who",
    "which",
    "one",
    "two",
    "very",
    "some",
    "many",
    "dan",
    "dengan",
    "yang",
    "untuk",
    "dari",
    "pada",
    "atau",
    "sebuah",
    "seorang",
    "para",
    "background",
    "concept",
    "isolated",
    "view",
];

fn issue(level: &'static str, code: &'static str, message: impl Into<String>) -> Issue {
    Issue { level, code, message: message.into() }
}

fn score(issues: &[Issue]) -> u8 {
    let penalty: i32 = issues.iter().map(|i| if i.level == "error" { 25 } else { 8 }).sum();
    (100 - penalty).clamp(0, 100) as u8
}

/// Per-asset rules. O(k) with k = keyword count.
pub fn check_item(it: &QcItem, p: &Platform) -> Vec<Issue> {
    let mut out = Vec::new();
    let title = it.title.trim();
    let tlen = title.chars().count();

    if p.has_csv && it.filename.trim().is_empty() {
        out.push(issue("error", "filename", "Filename kosong — platform mencocokkan metadata lewat nama file."));
    }
    if title.is_empty() {
        out.push(issue("error", "title_empty", "Judul kosong."));
    } else {
        if tlen > p.title_max {
            out.push(issue("error", "title_long", format!("Judul {tlen} karakter, batas {} {} karakter.", p.label, p.title_max)));
        } else if tlen > p.title_recommended {
            out.push(issue("warn", "title_long", format!("Judul {tlen} karakter; disarankan ≤ {} untuk {}.", p.title_recommended, p.label)));
        }
        let words = title.split_whitespace().count();
        if words < 4 {
            out.push(issue("warn", "title_short", "Judul terlalu pendek (< 4 kata); jelaskan subjek, aksi dan latar."));
        }
        if title.contains("...") || title.ends_with('.') {
            out.push(issue("warn", "title_punct", "Judul sebaiknya tanpa titik di akhir atau \"...\"."));
        }
        let letters: Vec<char> = title.chars().filter(|c| c.is_alphabetic()).collect();
        if letters.len() > 8 && letters.iter().all(|c| c.is_uppercase()) {
            out.push(issue("warn", "title_caps", "Judul huruf kapital semua terlihat seperti spam."));
        }
        if let Some(tm) = trademark_hit(title) {
            out.push(issue("error", "trademark", format!("Judul memuat merek dagang \"{tm}\".")));
        }
    }

    if p.uses_description && it.description.trim().is_empty() {
        out.push(issue("warn", "description_empty", format!("{} memakai deskripsi; isi satu kalimat deskripsi.", p.label)));
    }

    let n = it.keywords.len();
    if n < p.keywords_min {
        out.push(issue("error", "keywords_few", format!("Hanya {n} keyword; {} minta minimal {}.", p.label, p.keywords_min)));
    } else if n < 25 {
        out.push(issue("warn", "keywords_few", format!("{n} keyword; 25–49 keyword relevan biasanya lebih mudah ditemukan.")));
    }
    if n > p.keywords_max {
        out.push(issue("error", "keywords_many", format!("{n} keyword; batas {} {} (sisanya diabaikan).", p.label, p.keywords_max)));
    }

    let kw_norm: Vec<String> = it.keywords.iter().map(|k| norm(k)).filter(|k| !k.is_empty()).collect();
    let kw_set: HashSet<&str> = kw_norm.iter().map(String::as_str).collect();
    if kw_set.len() < kw_norm.len() {
        out.push(issue("warn", "keywords_dup", "Ada keyword ganda."));
    }

    // Singular/plural pairs waste slots: "flower" + "flowers", "berry" + "berries".
    let mut plural_pairs = Vec::new();
    for k in &kw_set {
        let candidates = [format!("{k}s"), format!("{k}es"), k.strip_suffix('y').map(|s| format!("{s}ies")).unwrap_or_default()];
        if let Some(pl) = candidates.iter().find(|c| !c.is_empty() && kw_set.contains(c.as_str())) {
            plural_pairs.push(format!("{k}/{pl}"));
        }
    }
    plural_pairs.sort();
    if !plural_pairs.is_empty() {
        out.push(issue("warn", "keywords_plural", format!("Bentuk tunggal & jamak sama-sama dipakai: {}.", plural_pairs.join(", "))));
    }

    let spam: Vec<&str> = SPAM_KEYWORDS.iter().copied().filter(|s| kw_set.contains(s)).collect();
    if !spam.is_empty() {
        out.push(issue("warn", "keywords_spam", format!("Keyword tidak bermakna/spam: {}.", spam.join(", "))));
    }
    let long: Vec<&str> = kw_norm.iter().filter(|k| k.split(' ').count() > 3).map(String::as_str).collect();
    if !long.is_empty() {
        out.push(issue("warn", "keywords_long", format!("Keyword lebih dari 3 kata: {}.", long.join(", "))));
    }
    let tm: Vec<&str> = it.keywords.iter().filter(|k| trademark_hit(k).is_some()).map(String::as_str).collect();
    if !tm.is_empty() {
        out.push(issue("error", "trademark", format!("Keyword merek dagang: {}.", tm.join(", "))));
    }

    // Adobe guidance: important title words should also be keywords.
    if p.id == "adobe" && !title.is_empty() && n > 0 {
        let kw_words: HashSet<&str> = kw_norm.iter().flat_map(|k| k.split(' ')).collect();
        let title_norm = norm(title);
        let mut missing: Vec<&str> = title_norm
            .split(' ')
            .filter(|w| w.chars().count() >= 4 && !STOPWORDS.contains(w) && !w.chars().all(|c| c.is_ascii_digit()))
            .filter(|w| !kw_words.contains(w) && !kw_words.contains(w.trim_end_matches('s')) && !kw_words.contains(format!("{w}s").as_str()))
            .collect();
        missing.dedup();
        if !missing.is_empty() {
            missing.truncate(6);
            out.push(issue("warn", "title_not_in_keywords", format!("Kata judul belum ada di keyword: {}.", missing.join(", "))));
        }
    }
    out
}

fn parse_dhash(hex: &str) -> Option<u64> {
    let h = hex.trim();
    if h.len() == 16 { u64::from_str_radix(h, 16).ok() } else { None }
}

/// Cross-asset duplicates: identical titles (O(n) hash map), near-identical keyword sets
/// (Jaccard ≥ 0.8) and visually near-identical previews (dHash Hamming ≤ 6). The pairwise
/// passes are O(n²·k); the caller caps n at `MAX_DUPLICATE_ITEMS`.
pub fn find_duplicates(items: &[QcItem]) -> (Vec<Vec<Issue>>, usize) {
    let n = items.len();
    let mut out: Vec<Vec<Issue>> = vec![Vec::new(); n];
    let label = |i: usize| -> String {
        let f = items[i].filename.trim();
        if f.is_empty() { format!("aset #{}", i + 1) } else { f.to_string() }
    };
    let mut pairs = 0usize;

    let mut by_title: HashMap<String, Vec<usize>> = HashMap::new();
    for (i, it) in items.iter().enumerate() {
        let t = norm(&it.title);
        if !t.is_empty() {
            by_title.entry(t).or_default().push(i);
        }
    }
    for group in by_title.values().filter(|g| g.len() > 1) {
        pairs += group.len() - 1;
        for &i in group {
            let others: Vec<String> = group.iter().filter(|&&j| j != i).take(3).map(|&j| label(j)).collect();
            out[i].push(issue("warn", "dup_title", format!("Judul sama persis dengan {}.", others.join(", "))));
        }
    }

    // Keyword sets as sorted interned IDs → linear-time intersection.
    let mut dict: HashMap<String, u32> = HashMap::new();
    let sets: Vec<Vec<u32>> = items
        .iter()
        .map(|it| {
            let mut v: Vec<u32> = it
                .keywords
                .iter()
                .map(|k| norm(k))
                .filter(|k| !k.is_empty())
                .map(|k| {
                    let next = dict.len() as u32;
                    *dict.entry(k).or_insert(next)
                })
                .collect();
            v.sort_unstable();
            v.dedup();
            v
        })
        .collect();
    let hashes: Vec<Option<u64>> = items.iter().map(|it| parse_dhash(&it.dhash)).collect();
    let mut kw_hits: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut img_hits: Vec<Vec<usize>> = vec![Vec::new(); n];

    for i in 0..n {
        for j in i + 1..n {
            let (a, b) = (&sets[i], &sets[j]);
            if a.len() >= 10 && b.len() >= 10 {
                // Upper bound on Jaccard is min/max: skip the merge when it cannot reach the threshold.
                let (lo, hi) = if a.len() < b.len() { (a.len(), b.len()) } else { (b.len(), a.len()) };
                if lo as f32 / hi as f32 >= KEYWORD_JACCARD {
                    let (mut x, mut y, mut inter) = (0, 0, 0usize);
                    while x < a.len() && y < b.len() {
                        match a[x].cmp(&b[y]) {
                            std::cmp::Ordering::Less => x += 1,
                            std::cmp::Ordering::Greater => y += 1,
                            std::cmp::Ordering::Equal => {
                                inter += 1;
                                x += 1;
                                y += 1;
                            }
                        }
                    }
                    let union = a.len() + b.len() - inter;
                    if inter as f32 / union as f32 >= KEYWORD_JACCARD {
                        kw_hits[i].push(j);
                        kw_hits[j].push(i);
                        pairs += 1;
                    }
                }
            }
            if let (Some(h1), Some(h2)) = (hashes[i], hashes[j])
                && (h1 ^ h2).count_ones() <= DHASH_MAX_DISTANCE
            {
                img_hits[i].push(j);
                img_hits[j].push(i);
                pairs += 1;
            }
        }
    }
    for i in 0..n {
        if !kw_hits[i].is_empty() {
            let names: Vec<String> = kw_hits[i].iter().take(3).map(|&j| label(j)).collect();
            let more = kw_hits[i].len().saturating_sub(3);
            out[i].push(issue(
                "warn",
                "dup_keywords",
                format!("Keyword ≥80% sama dengan {}{}. Variasikan agar tidak dianggap spam.", names.join(", "), if more > 0 { format!(" (+{more})") } else { String::new() }),
            ));
        }
        if !img_hits[i].is_empty() {
            let names: Vec<String> = img_hits[i].iter().take(3).map(|&j| label(j)).collect();
            out[i].push(issue("warn", "dup_image", format!("Gambar sangat mirip dengan {} — risiko ditolak sebagai \"similar content\".", names.join(", "))));
        }
    }
    (out, pairs)
}

pub fn run(req: &QcRequest) -> Result<QcResponse, String> {
    let p = platforms::get(&req.platform).or_else(|| platforms::get("adobe")).expect("adobe platform exists");
    if req.items.len() > 50_000 {
        return Err("Terlalu banyak aset untuk dicek sekaligus (maks. 50.000).".into());
    }
    let run_dupes = !req.skip_duplicates && req.items.len() <= MAX_DUPLICATE_ITEMS;
    let (dupes, pairs) = if run_dupes { find_duplicates(&req.items) } else { (vec![Vec::new(); req.items.len()], 0) };
    let results: Vec<QcResult> = req
        .items
        .iter()
        .zip(dupes)
        .map(|(it, duplicates)| {
            let issues = check_item(it, p);
            let all: Vec<Issue> = issues.iter().chain(duplicates.iter()).cloned().collect();
            QcResult { uid: it.uid.clone(), score: score(&all), issues, duplicates }
        })
        .collect();
    let average = if results.is_empty() { 0 } else { (results.iter().map(|r| r.score as u32).sum::<u32>() / results.len() as u32) as u8 };
    Ok(QcResponse { platform: p.id, results, average, duplicate_pairs: pairs })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kws(n: usize) -> Vec<String> {
        (0..n).map(|i| format!("word{i}")).collect()
    }

    fn good() -> QcItem {
        let mut k = vec!["sunset".to_string(), "beach".into(), "palm".into(), "tropical".into()];
        k.extend(kws(30));
        QcItem { uid: "a".into(), filename: "a.jpg".into(), title: "Tropical beach sunset with palm".into(), description: "d".into(), keywords: k, category_id: 11, ..Default::default() }
    }

    fn adobe() -> &'static Platform {
        platforms::get("adobe").unwrap()
    }

    #[test]
    fn clean_item_scores_100() {
        let issues = check_item(&good(), adobe());
        assert!(issues.is_empty(), "{issues:?}");
        assert_eq!(score(&issues), 100);
    }

    #[test]
    fn detects_plural_spam_trademark_and_missing_title_words() {
        let mut it = good();
        it.title = "Red flowers bouquet in glass vase".into();
        it.keywords = vec!["flower".into(), "flowers".into(), "berry".into(), "berries".into(), "stock photo".into(), "nike".into()];
        let codes: Vec<&str> = check_item(&it, adobe()).iter().map(|i| i.code).collect();
        for c in ["keywords_plural", "keywords_spam", "trademark", "title_not_in_keywords", "keywords_few"] {
            assert!(codes.contains(&c), "missing {c} in {codes:?}");
        }
    }

    #[test]
    fn platform_limits_differ() {
        let mut it = good();
        it.title = "A ".repeat(60).trim().to_string(); // 119 chars
        let fp = platforms::get("freepik").unwrap();
        assert!(check_item(&it, fp).iter().any(|i| i.code == "title_long" && i.level == "error"));
        assert!(check_item(&it, adobe()).iter().any(|i| i.code == "title_long" && i.level == "warn"));
        it.description.clear();
        assert!(check_item(&it, platforms::get("vecteezy").unwrap()).iter().any(|i| i.code == "description_empty"));
    }

    #[test]
    fn duplicates_titles_keywords_and_images() {
        let mut a = good();
        a.dhash = "ffff0000ffff0000".into();
        let mut b = good();
        b.uid = "b".into();
        b.filename = "b.jpg".into();
        b.dhash = "ffff0000ffff0001".into();
        let mut c = good();
        c.uid = "c".into();
        c.title = "Completely different".into();
        c.keywords = kws(30).into_iter().map(|k| k + "x").collect();
        c.dhash = "0000ffff0000ffff".into();
        let (d, pairs) = find_duplicates(&[a, b, c]);
        let codes = |v: &Vec<Issue>| v.iter().map(|i| i.code).collect::<Vec<_>>();
        assert_eq!(codes(&d[0]), vec!["dup_title", "dup_keywords", "dup_image"]);
        assert!(d[2].is_empty());
        assert_eq!(pairs, 3);
    }

    #[test]
    fn run_merges_and_averages() {
        let r = run(&QcRequest { platform: "adobe".into(), items: vec![good(), good()], skip_duplicates: false }).unwrap();
        assert_eq!(r.results[0].duplicates.len(), 2); // same title + same keywords
        assert!(r.results[0].score < 100);
        let r = run(&QcRequest { platform: "adobe".into(), items: vec![good(), good()], skip_duplicates: true }).unwrap();
        assert_eq!(r.average, 100);
    }
}
