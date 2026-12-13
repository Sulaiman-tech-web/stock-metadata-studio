use axum::{
    extract::Json,
    http::StatusCode,
    response::{Html, IntoResponse},
    routing::{get, post},
    Router,
};
use serde::{Deserialize, Serialize};
use std::net::SocketAddr;

const INDEX_HTML: &str = include_str!("../web/index.html");
const MAX_KEYWORDS: usize = 49;
const MAX_BATCH: usize = 100;

#[derive(Debug, Deserialize, Default, Clone)]
struct Options {
    #[serde(default)]
    language: String,
    #[serde(default)]
    asset_type: String,
    #[serde(default)]
    style: String,
    #[serde(default)]
    background: String,
    #[serde(default)]
    orientation: String,
    #[serde(default)]
    extra_keywords: String,
}

#[derive(Debug, Deserialize)]
struct GenerateRequest {
    subject: String,
    #[serde(default)]
    options: Options,
}

#[derive(Debug, Deserialize)]
struct BatchRequest {
    subjects: Vec<String>,
    #[serde(default)]
    options: Options,
}

#[derive(Debug, Serialize, Clone)]
struct Metadata {
    subject: String,
    title: String,
    description: String,
    keywords: Vec<String>,
    category: String,
    title_characters: usize,
    keyword_count: usize,
    notes: Vec<String>,
}

async fn home() -> Html<&'static str> {
    Html(INDEX_HTML)
}

async fn generate(Json(req): Json<GenerateRequest>) -> impl IntoResponse {
    if clean_subject(&req.subject).is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Masukkan subjek atau deskripsi aset terlebih dahulu." })),
        )
            .into_response();
    }
    (StatusCode::OK, Json(build_metadata(&req.subject, &req.options))).into_response()
}

async fn batch(Json(req): Json<BatchRequest>) -> impl IntoResponse {
    let subjects: Vec<String> = req
        .subjects
        .into_iter()
        .map(|s| clean_subject(&s))
        .filter(|s| !s.is_empty())
        .take(MAX_BATCH)
        .collect();

    if subjects.is_empty() {
        return (
            StatusCode::BAD_REQUEST,
            Json(serde_json::json!({ "error": "Masukkan minimal satu subjek. Satu subjek ditulis pada setiap baris." })),
        )
            .into_response();
    }

    let metadata: Vec<Metadata> = subjects
        .iter()
        .map(|subject| build_metadata(subject, &req.options))
        .collect();
    (StatusCode::OK, Json(serde_json::json!({ "results": metadata, "count": metadata.len() })))
        .into_response()
}

fn clean_subject(raw: &str) -> String {
    let mut value = raw.trim().replace('_', " ").replace('\\', " ");
    if let Some((stem, ext)) = value.rsplit_once('.') {
        let ext = ext.to_ascii_lowercase();
        if ["jpg", "jpeg", "png", "webp", "gif", "svg", "eps", "ai", "mp4", "mov", "tif", "tiff"]
            .contains(&ext.as_str())
        {
            value = stem.to_string();
        }
    }
    value = value.replace('-', " ");
    value.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn norm(value: &str) -> String {
    value
        .chars()
        .flat_map(|c| c.to_lowercase())
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn is_id(options: &Options) -> bool {
    options.language.eq_ignore_ascii_case("id")
}

fn choice<'a>(value: &'a str, allowed: &[&'a str], fallback: &'a str) -> &'a str {
    if allowed.contains(&value) { value } else { fallback }
}

fn first_char_upper(value: &str) -> String {
    let mut chars = value.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn trim_title(value: &str) -> (String, bool) {
    let chars: Vec<char> = value.chars().collect();
    if chars.len() <= 70 {
        return (value.trim().to_string(), false);
    }
    let mut shortened: String = chars.into_iter().take(67).collect();
    if let Some(index) = shortened.rfind(' ') {
        if index > 35 {
            shortened.truncate(index);
        }
    }
    (format!("{}...", shortened.trim_end()), true)
}

fn asset_label(asset_type: &str, id: bool) -> &'static str {
    match (asset_type, id) {
        ("vector", false) => "vector illustration",
        ("illustration", false) => "digital illustration",
        ("video", false) => "video footage",
        ("3d", false) => "3D render",
        ("photo", false) => "photo",
        ("vector", true) => "ilustrasi vektor",
        ("illustration", true) => "ilustrasi digital",
        ("video", true) => "rekaman video",
        ("3d", true) => "render 3D",
        _ if id => "foto",
        _ => "photo",
    }
}

fn style_label(style: &str, id: bool) -> &'static str {
    match (style, id) {
        ("minimal", false) => "minimal",
        ("realistic", false) => "realistic",
        ("flat", false) => "flat design",
        ("line-art", false) => "line art",
        ("watercolor", false) => "watercolor",
        ("3d-style", false) => "3D style",
        ("abstract", false) => "abstract",
        ("minimal", true) => "minimalis",
        ("realistic", true) => "realistis",
        ("flat", true) => "desain flat",
        ("line-art", true) => "seni garis",
        ("watercolor", true) => "cat air",
        ("3d-style", true) => "gaya 3D",
        ("abstract", true) => "abstrak",
        _ => "",
    }
}

fn background_label(background: &str, id: bool) -> &'static str {
    match (background, id) {
        ("transparent", false) => "transparent background",
        ("white", false) => "white background",
        ("gradient", false) => "gradient background",
        ("solid", false) => "solid background",
        ("transparent", true) => "latar belakang transparan",
        ("white", true) => "latar belakang putih",
        ("gradient", true) => "latar belakang gradasi",
        ("solid", true) => "latar belakang polos",
        _ => "",
    }
}

fn orientation_label(orientation: &str, id: bool) -> &'static str {
    match (orientation, id) {
        ("portrait", false) => "portrait orientation",
        ("landscape", false) => "landscape orientation",
        ("square", false) => "square format",
        ("vertical", false) => "vertical composition",
        ("horizontal", false) => "horizontal composition",
        ("portrait", true) => "orientasi potret",
        ("landscape", true) => "orientasi lanskap",
        ("square", true) => "format persegi",
        ("vertical", true) => "komposisi vertikal",
        ("horizontal", true) => "komposisi horizontal",
        _ => "",
    }
}

fn stop_word(word: &str, id: bool) -> bool {
    let en = "a an the and or with on in at of for from by to is are this that isolated background image illustration vector photo stock design copy space beautiful cute simple";
    let indo = "dan atau dengan di ke dari yang untuk pada dalam sebuah gambar ilustrasi vektor foto latar belakang desain indah lucu sederhana";
    if id { indo.split_whitespace().any(|w| w == word) } else { en.split_whitespace().any(|w| w == word) }
}

fn push_unique(list: &mut Vec<String>, candidate: &str) {
    let value = candidate.trim().trim_matches(|c: char| c == ',' || c == ';' || c == '"' || c == '\'');
    if value.is_empty() || value.chars().count() > 70 {
        return;
    }
    let key = norm(value);
    if key.is_empty() || list.iter().any(|existing| norm(existing) == key) {
        return;
    }
    list.push(value.to_string());
}

fn extend_topic_terms(terms: &mut Vec<&'static str>, matched: bool, words: &[&'static str]) {
    if matched {
        terms.extend_from_slice(words);
    }
}

fn topic_expansions(subject: &str, id: bool) -> Vec<&'static str> {
    let s = norm(subject);
    let mut terms: Vec<&'static str> = Vec::new();

    extend_topic_terms(&mut terms, contains_any(&s, &["cloud", "clouds", "sky", "awan", "langit"]), if id {
        &["awan", "langit", "cuaca", "atmosfer", "alam", "langit biru", "pemandangan langit", "luar ruangan", "siang hari", "ketenangan", "latar alam"]
    } else {
        &["cloud", "sky", "weather", "atmosphere", "nature", "blue sky", "cloudscape", "outdoors", "daylight", "serene", "sky background"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["cat", "kitten", "kucing"]), if id {
        &["kucing", "hewan", "peliharaan", "mamalia", "bulu", "kumis kucing", "hewan domestik", "perawatan hewan", "potret hewan"]
    } else {
        &["cat", "feline", "pet", "domestic animal", "mammal", "fur", "whiskers", "cute animal", "animal portrait", "pet care"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["dog", "puppy", "anjing"]), if id {
        &["anjing", "hewan", "peliharaan", "mamalia", "anjing domestik", "sahabat", "perawatan hewan", "potret hewan"]
    } else {
        &["dog", "canine", "puppy", "pet", "domestic animal", "mammal", "companion animal", "animal portrait", "pet care"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["flower", "flowers", "floral", "bunga"]), if id {
        &["bunga", "floral", "kelopak", "botani", "tanaman", "taman", "alam", "mekar", "dekorasi", "keindahan alam"]
    } else {
        &["flower", "floral", "petals", "botanical", "plant", "garden", "nature", "blossom", "bloom", "decoration", "natural beauty"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["mountain", "gunung", "landscape", "pemandangan"]), if id {
        &["gunung", "pemandangan", "alam", "luar ruangan", "liar", "puncak", "perjalanan", "petualangan", "panorama", "bentang alam"]
    } else {
        &["mountain", "landscape", "nature", "outdoors", "wilderness", "peak", "scenic", "travel", "adventure", "panorama"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["tree", "forest", "hutan", "pohon"]), if id {
        &["pohon", "hutan", "alam", "tanaman", "ekologi", "lingkungan", "daun", "konservasi", "luar ruangan"]
    } else {
        &["tree", "forest", "nature", "plant", "ecology", "environment", "leaves", "conservation", "outdoors"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["business", "office", "meeting", "bisnis", "kantor", "rapat"]), if id {
        &["bisnis", "kantor", "profesional", "kerja", "tim", "kolaborasi", "perusahaan", "produktivitas", "karier", "komunikasi"]
    } else {
        &["business", "office", "professional", "work", "teamwork", "collaboration", "corporate", "productivity", "career", "communication"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["technology", "digital", "computer", "technology", "teknologi", "komputer", "digital"]), if id {
        &["teknologi", "digital", "inovasi", "komputer", "perangkat lunak", "jaringan", "internet", "data", "modern", "komunikasi"]
    } else {
        &["technology", "digital", "innovation", "computer", "software", "network", "internet", "data", "modern", "communication"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["food", "coffee", "cake", "bread", "makanan", "kopi", "kue", "roti"]), if id {
        &["makanan", "kuliner", "minuman", "bahan makanan", "lezat", "dapur", "resep", "hidangan", "gizi"]
    } else {
        &["food", "culinary", "beverage", "ingredient", "delicious", "kitchen", "recipe", "meal", "nutrition"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["map", "usa", "united states", "america", "peta", "amerika", "amerika serikat"]), if id {
        &["peta", "geografi", "kartografi", "lokasi", "wilayah", "negara", "perjalanan", "navigasi", "infografis"]
    } else {
        &["map", "geography", "cartography", "location", "region", "country", "travel", "navigation", "infographic"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["abstract", "gradient", "pattern", "abstrak", "gradasi", "pola"]), if id {
        &["abstrak", "pola", "tekstur", "latar belakang", "geometris", "modern", "dekoratif", "desain", "kreatif"]
    } else {
        &["abstract", "pattern", "texture", "background", "geometric", "modern", "decorative", "design", "creative"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["sunset", "sunrise", "matahari terbenam", "matahari terbit"]), if id {
        &["matahari terbenam", "matahari terbit", "senja", "fajar", "langit", "cahaya alami", "pemandangan", "alam"]
    } else {
        &["sunset", "sunrise", "twilight", "dawn", "sky", "natural light", "landscape", "nature"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["ocean", "sea", "beach", "pantai", "laut", "samudra"]), if id {
        &["laut", "pantai", "samudra", "air", "ombak", "pesisir", "liburan", "alam", "perjalanan"]
    } else {
        &["ocean", "sea", "beach", "water", "waves", "coastline", "vacation", "nature", "travel"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["christmas", "natal"]), if id {
        &["natal", "perayaan", "liburan", "musim dingin", "dekorasi", "hadiah", "meriah"]
    } else {
        &["christmas", "holiday", "celebration", "winter", "decoration", "gift", "festive"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["autumn", "fall", "musim gugur"]), if id {
        &["musim gugur", "daun", "musiman", "alam", "warna musim gugur", "pemandangan"]
    } else {
        &["autumn", "fall season", "leaves", "seasonal", "nature", "fall colors", "landscape"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["heart", "love", "cinta", "hati"]), if id {
        &["cinta", "hati", "romantis", "kasih sayang", "emosi", "hubungan", "simbol"]
    } else {
        &["heart", "love", "romance", "affection", "emotion", "relationship", "symbol"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["car", "vehicle", "mobil", "kendaraan"]), if id {
        &["mobil", "kendaraan", "transportasi", "otomotif", "perjalanan", "jalan", "mesin"]
    } else {
        &["car", "vehicle", "transportation", "automotive", "travel", "road", "engine"]
    });
    extend_topic_terms(&mut terms, contains_any(&s, &["person", "people", "woman", "man", "family", "orang", "wanita", "pria", "keluarga"]), if id {
        &["orang", "manusia", "gaya hidup", "keluarga", "komunikasi", "aktivitas", "masyarakat"]
    } else {
        &["person", "people", "lifestyle", "family", "communication", "activity", "people concept"]
    });
    terms
}

fn contains_any(subject: &str, variants: &[&str]) -> bool {
    variants.iter().any(|variant| {
        let needle = norm(variant);
        subject == needle || subject.contains(format!(" {} ", needle).as_str()) || subject.starts_with(format!("{} ", needle).as_str()) || subject.ends_with(format!(" {}", needle).as_str())
    })
}

fn infer_category(subject: &str, id: bool) -> &'static str {
    let s = norm(subject);
    if contains_any(&s, &["cat", "dog", "animal", "bird", "kucing", "anjing", "hewan", "burung"]) {
        if id { "Hewan" } else { "Animals" }
    } else if contains_any(&s, &["flower", "tree", "forest", "mountain", "cloud", "sky", "ocean", "beach", "bunga", "pohon", "hutan", "gunung", "awan", "langit", "laut", "pantai"]) {
        if id { "Alam" } else { "Nature" }
    } else if contains_any(&s, &["business", "office", "meeting", "bisnis", "kantor", "rapat"]) {
        if id { "Bisnis" } else { "Business" }
    } else if contains_any(&s, &["technology", "computer", "digital", "teknologi", "komputer"]) {
        if id { "Teknologi" } else { "Technology" }
    } else if contains_any(&s, &["food", "coffee", "cake", "bread", "makanan", "kopi", "kue", "roti"]) {
        if id { "Makanan dan Minuman" } else { "Food and Drink" }
    } else if contains_any(&s, &["map", "usa", "america", "travel", "city", "peta", "amerika", "perjalanan", "kota"]) {
        if id { "Perjalanan" } else { "Travel" }
    } else if contains_any(&s, &["abstract", "gradient", "pattern", "icon", "vector", "abstrak", "gradasi", "pola", "ikon", "vektor"]) {
        if id { "Sumber Daya Grafis" } else { "Graphic Resources" }
    } else if id { "Lainnya" } else { "Other" }
}

fn build_metadata(raw_subject: &str, options: &Options) -> Metadata {
    let id = is_id(options);
    let subject = clean_subject(raw_subject);
    let asset_type = choice(&options.asset_type, &["photo", "vector", "illustration", "video", "3d"], "vector");
    let style = choice(&options.style, &["none", "minimal", "realistic", "flat", "line-art", "watercolor", "3d-style", "abstract"], "none");
    let background = choice(&options.background, &["none", "transparent", "white", "gradient", "solid"], "none");
    let orientation = choice(&options.orientation, &["none", "portrait", "landscape", "square", "vertical", "horizontal"], "none");
    let asset = asset_label(asset_type, id);
    let style_text = style_label(style, id);
    let bg_text = background_label(background, id);
    let orientation_text = orientation_label(orientation, id);

    let mut title_parts = vec![subject.clone()];
    if !style_text.is_empty() && !norm(&subject).contains(&norm(style_text)) {
        title_parts.push(if id { format!("bergaya {}", style_text) } else { format!("in {} style", style_text) });
    }
    let asset_norm = norm(asset);
    if !norm(&subject).contains(&asset_norm) {
        title_parts.push(asset.to_string());
    }
    if !bg_text.is_empty() && !norm(&subject).contains(&norm(bg_text)) {
        title_parts.push(if id { format!("dengan {}", bg_text) } else { format!("on {}", bg_text) });
    }
    let title_raw = first_char_upper(&title_parts.join(" "));
    let (title, title_was_trimmed) = trim_title(&title_raw);

    let kind = match (asset_type, id) {
        ("vector", false) => "vector illustration",
        ("illustration", false) => "digital illustration",
        ("video", false) => "video clip",
        ("3d", false) => "3D render",
        ("photo", false) => "photograph",
        ("vector", true) => "ilustrasi vektor",
        ("illustration", true) => "ilustrasi digital",
        ("video", true) => "klip video",
        ("3d", true) => "render 3D",
        _ => "foto",
    };
    let style_phrase = if style_text.is_empty() { String::new() } else if id { format!(" bergaya {}", style_text) } else { format!(" in {} style", style_text) };
    let bg_phrase = if bg_text.is_empty() { String::new() } else if id { format!(" dengan {}", bg_text) } else { format!(" on {}", bg_text) };
    let description = if id {
        format!("Aset {}{} yang menampilkan {}{}, cocok untuk desain, materi pemasaran, presentasi, dan konten digital.", kind, style_phrase, subject, bg_phrase)
    } else {
        format!("A {}{} featuring {}, suitable for design, marketing materials, presentations, and digital content{}.", kind, style_phrase, subject, bg_phrase)
    };

    let mut keywords: Vec<String> = Vec::new();
    let normalized_subject = norm(&subject);
    let subject_words: Vec<String> = normalized_subject
        .split_whitespace()
        .map(|s| s.to_string())
        .filter(|word| !stop_word(word, id) && word.chars().count() > 1)
        .collect();

    if subject_words.len() <= 7 {
        push_unique(&mut keywords, &subject.to_lowercase());
    }
    let raw_tokens: Vec<&str> = normalized_subject.split_whitespace().collect();
    for pair in raw_tokens.windows(2) {
        if !stop_word(pair[0], id) && !stop_word(pair[1], id)
            && pair[0].chars().count() > 1 && pair[1].chars().count() > 1
        {
            push_unique(&mut keywords, &format!("{} {}", pair[0], pair[1]));
        }
    }
    for word in &subject_words {
        push_unique(&mut keywords, word);
    }
    if !style_text.is_empty() { push_unique(&mut keywords, style_text); }
    if !bg_text.is_empty() { push_unique(&mut keywords, bg_text); }
    if !orientation_text.is_empty() { push_unique(&mut keywords, orientation_text); }
    push_unique(&mut keywords, asset);

    for extra in options.extra_keywords.split(|c| c == ',' || c == ';' || c == '\n') {
        push_unique(&mut keywords, extra);
    }
    for term in topic_expansions(&subject, id) {
        push_unique(&mut keywords, term);
    }

    // A few safe, asset-type-specific terms can help describe the file format.
    match (asset_type, id) {
        ("vector", false) => { push_unique(&mut keywords, "scalable graphic"); push_unique(&mut keywords, "editable design"); }
        ("vector", true) => { push_unique(&mut keywords, "grafis skalabel"); push_unique(&mut keywords, "desain yang dapat diedit"); }
        ("photo", false) => { push_unique(&mut keywords, "photography"); push_unique(&mut keywords, "visual content"); }
        ("photo", true) => { push_unique(&mut keywords, "fotografi"); push_unique(&mut keywords, "konten visual"); }
        ("video", false) => { push_unique(&mut keywords, "motion footage"); push_unique(&mut keywords, "moving image"); }
        ("video", true) => { push_unique(&mut keywords, "rekaman bergerak"); push_unique(&mut keywords, "konten video"); }
        _ => {}
    }
    keywords.truncate(MAX_KEYWORDS);

    let mut notes = vec![if id {
        "Generator ini memakai aturan lokal, bukan pengenalan visual. Cocokkan setiap keyword dengan aset sebenarnya.".to_string()
    } else {
        "This generator uses local rules, not visual recognition. Verify every keyword against the actual asset.".to_string()
    }];
    if title_was_trimmed {
        notes.push(if id { "Judul dipersingkat agar mendekati batas 70 karakter." } else { "Title was shortened to stay within the 70-character target." }.to_string());
    }
    if id {
        notes.push("Periksa ejaan, bahasa metadata akun kontributor, hak cipta, dan kebutuhan release sebelum mengunggah.".to_string());
    } else {
        notes.push("Check spelling, contributor-account language, intellectual property, and release requirements before uploading.".to_string());
    }

    Metadata {
        subject,
        title_characters: title.chars().count(),
        keyword_count: keywords.len(),
        title,
        description,
        keywords,
        category: infer_category(raw_subject, id).to_string(),
        notes,
    }
}

#[tokio::main]
async fn main() {
    let app = Router::new()
        .route("/", get(home))
        .route("/api/generate", post(generate))
        .route("/api/batch", post(batch));

    let addr = SocketAddr::from(([127, 0, 0, 1], 3000));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .expect("Gagal membuka port 3000. Pastikan port tersebut tidak sedang digunakan.");
    println!("\nStock Metadata Studio berjalan di http://127.0.0.1:3000");
    println!("Mode lokal: tidak menggunakan API key dan tidak mengirim data ke layanan AI eksternal.\n");
    axum::serve(listener, app)
        .await
        .expect("Server berhenti karena terjadi kesalahan.");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn title_is_limited_to_seventy_characters() {
        let (title, trimmed) = trim_title("A very long sample subject title that should be shortened because it is intentionally much longer than the seventy character limit");
        assert!(trimmed);
        assert!(title.chars().count() <= 70);
    }

    #[test]
    fn keywords_are_unique_and_limited() {
        let mut keywords = Vec::new();
        push_unique(&mut keywords, "Blue Sky");
        push_unique(&mut keywords, "blue sky");
        assert_eq!(keywords.len(), 1);
    }

    #[test]
    fn strips_common_image_extension() {
        assert_eq!(clean_subject("blue-clouds.png"), "blue clouds");
    }

    #[test]
    fn generated_metadata_respects_stock_limits() {
        let metadata = build_metadata(
            "blue sky with fluffy white clouds",
            &Options { language: "en".into(), asset_type: "vector".into(), style: "minimal".into(), background: "transparent".into(), orientation: "none".into(), extra_keywords: "copy space, sky background".into() },
        );
        assert!(metadata.title.chars().count() <= 70);
        assert!(metadata.keywords.len() <= 49);
        assert!(metadata.keywords.iter().any(|word| word.as_str() == "blue sky"));
    }
}
