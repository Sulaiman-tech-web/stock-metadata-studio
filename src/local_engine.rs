//! Offline, rule-based metadata engine. Used when no API key is configured or the user
//! explicitly picks "Local". It never sees pixels: quality depends on the hint/filename.

use std::collections::HashSet;
use std::sync::LazyLock;

use crate::models::{norm, sanitize, strip_trademarks, Metadata, Options};

/// One topic in the local dictionary. `triggers` are matched as whole words/phrases
/// (simple plural "s"/"es" tolerated) against the normalised subject.
struct Topic {
    triggers: &'static [&'static str],
    en: &'static [&'static str],
    id: &'static [&'static str],
    category: u8,
}

macro_rules! topic {
    ($cat:expr, [$($t:expr),*], [$($en:expr),*], [$($id:expr),*]) => {
        Topic { triggers: &[$($t),*], en: &[$($en),*], id: &[$($id),*], category: $cat }
    };
}

// Order matters only for category inference: the first matching topic wins.
static TOPICS: &[Topic] = &[
    topic!(1, ["cat", "kitten", "kucing", "anak kucing"], ["cat", "feline", "kitten", "pet", "domestic animal", "mammal", "fur", "whiskers", "animal portrait", "pet care"], ["kucing", "hewan peliharaan", "anak kucing", "mamalia", "bulu", "kumis", "hewan domestik", "potret hewan"]),
    topic!(1, ["dog", "puppy", "anjing", "anak anjing"], ["dog", "canine", "puppy", "pet", "domestic animal", "mammal", "companion", "loyal", "animal portrait", "pet care"], ["anjing", "anak anjing", "hewan peliharaan", "mamalia", "sahabat", "setia", "potret hewan"]),
    topic!(1, ["bird", "burung", "parrot", "eagle", "owl", "elang", "burung hantu"], ["bird", "avian", "feathers", "wings", "wildlife", "beak", "ornithology", "nature", "flying"], ["burung", "unggas", "bulu", "sayap", "satwa liar", "paruh", "alam", "terbang"]),
    topic!(1, ["fish", "ikan", "shark", "hiu", "whale", "paus", "dolphin", "lumba lumba", "coral", "karang"], ["fish", "marine life", "underwater", "sea creature", "aquatic", "ocean", "reef", "swimming", "wildlife"], ["ikan", "biota laut", "bawah laut", "makhluk laut", "akuatik", "laut", "terumbu", "berenang"]),
    topic!(1, ["horse", "cow", "sheep", "goat", "chicken", "kuda", "sapi", "domba", "kambing", "ayam", "farm animal"], ["farm animal", "livestock", "farm", "agriculture", "countryside", "rural", "animal", "barn"], ["hewan ternak", "ternak", "peternakan", "pertanian", "pedesaan", "hewan", "kandang"]),
    topic!(1, ["lion", "tiger", "elephant", "giraffe", "zebra", "bear", "monkey", "singa", "harimau", "gajah", "jerapah", "beruang", "monyet", "wildlife"], ["wild animal", "wildlife", "safari", "nature", "predator", "jungle", "mammal", "conservation", "zoo"], ["hewan liar", "satwa liar", "safari", "alam", "predator", "hutan", "mamalia", "konservasi", "kebun binatang"]),
    topic!(1, ["butterfly", "bee", "insect", "kupu kupu", "lebah", "serangga", "ladybug"], ["insect", "bug", "wings", "macro", "pollination", "garden", "nature", "wildlife"], ["serangga", "sayap", "makro", "penyerbukan", "taman", "alam", "satwa"]),
    topic!(14, ["flower", "floral", "rose", "tulip", "sunflower", "bunga", "mawar", "bunga matahari", "bouquet", "buket"], ["flower", "floral", "petals", "blossom", "bloom", "botanical", "garden", "spring", "decoration", "natural beauty"], ["bunga", "floral", "kelopak", "mekar", "botani", "taman", "musim semi", "dekorasi", "keindahan alam"]),
    topic!(14, ["leaf", "leaves", "plant", "houseplant", "monstera", "daun", "tanaman", "botanical", "botani", "succulent", "cactus", "kaktus"], ["plant", "leaf", "foliage", "botanical", "green", "nature", "growth", "gardening", "organic", "tropical leaves"], ["tanaman", "daun", "dedaunan", "botani", "hijau", "alam", "pertumbuhan", "berkebun", "organik"]),
    topic!(5, ["tree", "forest", "pohon", "hutan", "woods", "jungle", "rimba"], ["tree", "forest", "woodland", "nature", "environment", "ecology", "conservation", "green", "outdoors"], ["pohon", "hutan", "rimba", "alam", "lingkungan", "ekologi", "konservasi", "hijau", "luar ruangan"]),
    topic!(5, ["recycle", "recycling", "eco", "ecology", "sustainability", "sustainable", "daur ulang", "climate", "iklim", "renewable", "solar panel", "wind turbine", "pollution", "polusi", "earth day"], ["sustainability", "ecology", "environment", "eco friendly", "green energy", "climate change", "recycling", "renewable energy", "earth", "conservation"], ["keberlanjutan", "ekologi", "lingkungan", "ramah lingkungan", "energi hijau", "perubahan iklim", "daur ulang", "energi terbarukan", "bumi"]),
    topic!(11, ["mountain", "gunung", "landscape", "pemandangan", "hill", "bukit", "valley", "lembah", "volcano", "gunung berapi", "rice field", "sawah", "terrace", "terasering"], ["landscape", "mountain", "scenic", "nature", "outdoors", "panorama", "travel", "hiking", "wilderness", "valley"], ["pemandangan", "gunung", "bentang alam", "alam", "luar ruangan", "panorama", "perjalanan", "pendakian", "lembah"]),
    topic!(11, ["sky", "cloud", "clouds", "langit", "awan", "cloudscape"], ["sky", "cloud", "cloudscape", "blue sky", "weather", "atmosphere", "heaven", "daylight", "air", "sky background"], ["langit", "awan", "langit biru", "cuaca", "atmosfer", "siang hari", "udara", "latar langit"]),
    topic!(11, ["sunset", "sunrise", "dusk", "dawn", "golden hour", "matahari terbenam", "matahari terbit", "senja", "fajar"], ["sunset", "sunrise", "golden hour", "dusk", "dawn", "twilight", "sun", "evening", "silhouette", "warm light"], ["matahari terbenam", "matahari terbit", "senja", "fajar", "matahari", "sore", "siluet", "cahaya hangat"]),
    topic!(11, ["beach", "ocean", "sea", "pantai", "laut", "samudra", "wave", "ombak", "island", "pulau", "coast"], ["beach", "sea", "ocean", "coast", "waves", "sand", "tropical", "summer", "vacation", "seascape"], ["pantai", "laut", "samudra", "pesisir", "ombak", "pasir", "tropis", "liburan", "musim panas"]),
    topic!(11, ["lake", "river", "waterfall", "danau", "sungai", "air terjun"], ["water", "lake", "river", "waterfall", "nature", "reflection", "scenic", "freshwater", "tranquil"], ["air", "danau", "sungai", "air terjun", "alam", "pantulan", "tenang"]),
    topic!(11, ["snow", "winter", "salju", "musim dingin", "ice", "es", "frozen"], ["winter", "snow", "cold", "frost", "ice", "snowy", "season", "frozen", "december"], ["musim dingin", "salju", "dingin", "embun beku", "es", "musim"]),
    topic!(11, ["autumn", "fall", "musim gugur"], ["autumn", "fall", "fall season", "autumn leaves", "orange", "seasonal", "foliage", "october"], ["musim gugur", "daun gugur", "oranye", "musiman", "dedaunan"]),
    topic!(11, ["desert", "gurun", "sand dune", "bukit pasir"], ["desert", "sand dunes", "arid", "dry", "hot", "sahara", "landscape", "barren"], ["gurun", "bukit pasir", "gersang", "kering", "panas", "pemandangan"]),
    topic!(2, ["building", "architecture", "skyscraper", "house", "home", "bangunan", "arsitektur", "gedung", "rumah", "interior", "facade"], ["architecture", "building", "structure", "exterior", "construction", "modern architecture", "real estate", "facade", "urban"], ["arsitektur", "bangunan", "gedung", "struktur", "eksterior", "konstruksi", "properti", "perkotaan"]),
    topic!(2, ["city", "cityscape", "skyline", "street", "kota", "jalan", "downtown", "urban"], ["city", "cityscape", "urban", "skyline", "street", "downtown", "metropolis", "travel destination", "buildings"], ["kota", "pemandangan kota", "perkotaan", "jalan", "pusat kota", "metropolitan", "gedung"]),
    topic!(2, ["room", "living room", "bedroom", "kitchen", "ruang tamu", "kamar", "dapur", "furniture", "sofa", "mebel"], ["interior", "interior design", "room", "home decor", "furniture", "cozy", "apartment", "living space", "modern home"], ["interior", "desain interior", "ruangan", "dekorasi rumah", "mebel", "nyaman", "apartemen"]),
    topic!(3, ["business", "office", "meeting", "bisnis", "kantor", "rapat", "corporate", "startup", "entrepreneur", "pengusaha", "finance", "keuangan", "money", "uang", "marketing", "pemasaran"], ["business", "office", "corporate", "teamwork", "professional", "strategy", "success", "finance", "work", "management"], ["bisnis", "kantor", "perusahaan", "kerja sama tim", "profesional", "strategi", "sukses", "keuangan", "kerja", "manajemen"]),
    topic!(3, ["chart", "graph", "infographic", "diagram", "grafik", "infografis", "statistic", "statistik", "data"], ["infographic", "chart", "graph", "data visualization", "statistics", "diagram", "presentation", "report", "analytics"], ["infografis", "grafik", "diagram", "visualisasi data", "statistik", "presentasi", "laporan", "analitik"]),
    topic!(3, ["shopping", "sale", "discount", "belanja", "diskon", "ecommerce", "e commerce", "cart", "store", "toko"], ["shopping", "sale", "discount", "retail", "ecommerce", "promotion", "store", "customer", "consumerism", "marketing"], ["belanja", "diskon", "promo", "ritel", "toko", "pelanggan", "e-commerce", "pemasaran"]),
    topic!(4, ["coffee", "kopi", "tea", "teh", "juice", "jus", "drink", "minuman", "cocktail", "beer", "wine", "smoothie", "latte", "cappuccino"], ["drink", "beverage", "refreshment", "cup", "glass", "cafe", "fresh", "hot drink", "cold drink"], ["minuman", "segar", "cangkir", "gelas", "kafe", "minuman panas", "minuman dingin"]),
    topic!(7, ["food", "makanan", "meal", "dish", "hidangan", "cake", "kue", "bread", "roti", "fruit", "buah", "vegetable", "sayur", "pizza", "burger", "rice", "nasi", "noodle", "mie", "dessert", "salad", "breakfast", "sarapan"], ["food", "meal", "delicious", "tasty", "cuisine", "fresh", "healthy eating", "cooking", "gourmet", "nutrition"], ["makanan", "hidangan", "lezat", "enak", "kuliner", "segar", "makan sehat", "memasak", "gizi"]),
    topic!(13, ["woman", "man", "people", "person", "girl", "boy", "child", "kid", "family", "wanita", "pria", "orang", "anak", "keluarga", "perempuan", "laki laki", "portrait", "potret", "couple", "pasangan", "senior", "lansia"], ["people", "person", "lifestyle", "portrait", "human", "adult", "happy", "real people", "authentic", "casual"], ["orang", "manusia", "gaya hidup", "potret", "dewasa", "bahagia", "autentik", "santai"]),
    topic!(12, ["fashion", "clothes", "clothing", "dress", "shoes", "sneakers", "pakaian", "baju", "sepatu"], ["fashion", "style", "clothing", "trendy", "elegant", "apparel", "accessories", "outfit", "footwear"], ["fesyen", "gaya", "pakaian", "trendi", "elegan", "aksesori", "busana", "alas kaki"]),
    topic!(12, ["beauty", "kecantikan", "makeup", "cosmetic", "kosmetik", "skincare", "lipstick", "lipstik"], ["beauty", "cosmetics", "makeup", "skincare", "self care", "glamour", "spa", "personal care"], ["kecantikan", "kosmetik", "riasan", "perawatan kulit", "perawatan diri", "glamor"]),
    topic!(12, ["health", "medical", "doctor", "hospital", "kesehatan", "medis", "dokter", "rumah sakit", "medicine", "obat", "nurse", "perawat", "wellness"], ["healthcare", "medical", "health", "medicine", "hospital", "doctor", "wellness", "care", "clinic", "treatment"], ["kesehatan", "medis", "obat", "rumah sakit", "dokter", "perawatan", "klinik", "pengobatan"]),
    topic!(18, ["sport", "sports", "olahraga", "football", "soccer", "sepak bola", "basketball", "basket", "tennis", "running", "lari", "gym", "fitness", "yoga", "cycling", "bersepeda", "swimming", "renang", "badminton", "bulu tangkis"], ["sport", "fitness", "exercise", "training", "active", "athlete", "healthy lifestyle", "workout", "competition", "energy"], ["olahraga", "kebugaran", "latihan", "aktif", "atlet", "gaya hidup sehat", "kompetisi", "energi"]),
    topic!(19, ["technology", "teknologi", "computer", "komputer", "laptop", "smartphone", "phone", "ponsel", "digital", "internet", "network", "jaringan", "software", "code", "coding", "kode", "ai", "artificial intelligence", "kecerdasan buatan", "robot", "cyber", "server", "cloud computing", "blockchain", "crypto"], ["technology", "digital", "innovation", "computer", "internet", "network", "futuristic", "software", "data", "connection"], ["teknologi", "digital", "inovasi", "komputer", "internet", "jaringan", "futuristik", "perangkat lunak", "data", "koneksi"]),
    topic!(19, ["icon", "ikon", "ui", "ux", "app", "aplikasi", "button", "tombol", "web", "website", "interface", "user interface"], ["icon", "symbol", "sign", "ui", "web design", "app", "button", "interface", "pictogram", "element"], ["ikon", "simbol", "tanda", "desain web", "aplikasi", "tombol", "antarmuka", "piktogram", "elemen"]),
    topic!(16, ["science", "sains", "laboratory", "laboratorium", "chemistry", "kimia", "biology", "biologi", "physics", "fisika", "dna", "molecule", "molekul", "microscope", "mikroskop", "space", "planet", "galaxy", "galaksi", "astronomy", "astronomi", "rocket", "roket", "moon", "bulan", "star", "bintang"], ["science", "research", "laboratory", "experiment", "discovery", "education", "scientific", "innovation", "biology", "chemistry"], ["sains", "penelitian", "laboratorium", "eksperimen", "penemuan", "pendidikan", "ilmiah", "inovasi"]),
    topic!(16, ["education", "pendidikan", "school", "sekolah", "student", "siswa", "mahasiswa", "book", "buku", "learning", "belajar", "classroom", "kelas", "teacher", "guru", "graduation", "wisuda"], ["education", "learning", "school", "study", "student", "knowledge", "teaching", "classroom", "back to school", "academic"], ["pendidikan", "belajar", "sekolah", "studi", "siswa", "pengetahuan", "mengajar", "kelas", "akademik"]),
    topic!(20, ["car", "mobil", "vehicle", "kendaraan", "truck", "truk", "bus", "motorcycle", "motor", "sepeda motor", "train", "kereta", "airplane", "pesawat", "ship", "kapal", "bicycle", "sepeda", "traffic", "lalu lintas"], ["transport", "transportation", "vehicle", "travel", "road", "traffic", "mobility", "journey", "logistics", "speed"], ["transportasi", "kendaraan", "perjalanan", "jalan", "lalu lintas", "mobilitas", "logistik", "kecepatan"]),
    topic!(21, ["travel", "perjalanan", "vacation", "liburan", "holiday trip", "tourism", "pariwisata", "tourist", "turis", "landmark", "map", "peta", "passport", "paspor", "luggage", "koper", "bali", "indonesia", "temple", "candi", "pura"], ["travel", "tourism", "vacation", "destination", "adventure", "journey", "trip", "explore", "landmark", "sightseeing"], ["perjalanan", "pariwisata", "liburan", "destinasi", "petualangan", "wisata", "jelajah", "tempat wisata"]),
    topic!(15, ["christmas", "natal", "xmas", "santa"], ["christmas", "holiday", "festive", "celebration", "december", "winter holiday", "xmas", "seasonal", "greeting card", "decoration"], ["natal", "hari raya", "meriah", "perayaan", "desember", "liburan musim dingin", "kartu ucapan", "dekorasi"]),
    topic!(15, ["ramadan", "ramadhan", "eid", "lebaran", "idul fitri", "idul adha", "mosque", "masjid", "islamic", "islami", "muslim", "ketupat", "iftar", "hijab"], ["ramadan", "eid", "islamic", "muslim", "religion", "celebration", "mosque", "crescent", "lantern", "greeting card"], ["ramadan", "lebaran", "idul fitri", "islami", "muslim", "agama", "perayaan", "masjid", "bulan sabit", "lentera", "kartu ucapan"]),
    topic!(15, ["halloween", "pumpkin", "labu", "witch", "penyihir", "ghost", "hantu", "spooky"], ["halloween", "spooky", "october", "pumpkin", "scary", "holiday", "autumn", "trick or treat", "party", "costume"], ["halloween", "seram", "oktober", "labu", "menakutkan", "perayaan", "pesta", "kostum"]),
    topic!(15, ["chinese new year", "lunar new year", "imlek", "lantern", "lampion", "dragon", "naga"], ["lunar new year", "chinese new year", "celebration", "red", "gold", "lantern", "tradition", "festival", "asian culture"], ["imlek", "tahun baru imlek", "perayaan", "merah", "emas", "lampion", "tradisi", "festival", "budaya asia"]),
    topic!(15, ["wedding", "pernikahan", "bride", "pengantin", "valentine", "anniversary"], ["wedding", "love", "romance", "celebration", "ceremony", "marriage", "couple", "romantic", "invitation"], ["pernikahan", "cinta", "romantis", "perayaan", "upacara", "pasangan", "undangan"]),
    topic!(15, ["birthday", "ulang tahun", "party", "pesta", "celebration", "perayaan", "confetti", "balloon", "balon", "new year", "tahun baru", "anniversary"], ["celebration", "party", "birthday", "festive", "fun", "event", "confetti", "greeting", "congratulations"], ["perayaan", "pesta", "ulang tahun", "meriah", "seru", "acara", "selamat", "ucapan"]),
    topic!(15, ["culture", "budaya", "traditional", "tradisional", "batik", "wayang", "dance", "tari", "religion", "agama", "church", "gereja"], ["culture", "tradition", "traditional", "heritage", "ethnic", "art", "custom", "authentic", "cultural"], ["budaya", "tradisi", "tradisional", "warisan", "etnik", "seni", "adat", "autentik"]),
    topic!(6, ["love", "heart", "cinta", "hati", "emotion", "emosi", "happy", "bahagia", "sad", "sedih", "stress", "stres", "mental health", "kesehatan mental", "calm", "tenang", "anxiety", "kecemasan", "motivation", "motivasi", "mindfulness"], ["emotion", "feeling", "mood", "mental health", "wellbeing", "mindset", "concept", "inspiration", "positive"], ["emosi", "perasaan", "suasana hati", "kesehatan mental", "kesejahteraan", "pola pikir", "konsep", "inspirasi", "positif"]),
    topic!(17, ["poverty", "kemiskinan", "equality", "kesetaraan", "diversity", "keberagaman", "protest", "protes", "charity", "amal", "donation", "donasi", "volunteer", "relawan", "refugee", "pengungsi", "inclusion"], ["social issues", "community", "society", "diversity", "equality", "humanity", "support", "awareness", "charity", "solidarity"], ["isu sosial", "komunitas", "masyarakat", "keberagaman", "kesetaraan", "kemanusiaan", "dukungan", "kesadaran", "amal", "solidaritas"]),
    topic!(10, ["factory", "pabrik", "industry", "industri", "industrial", "machine", "mesin", "construction", "konstruksi", "worker", "pekerja", "engineering", "teknik", "warehouse", "gudang", "manufacturing", "oil", "minyak", "mining", "tambang"], ["industry", "industrial", "manufacturing", "factory", "engineering", "machinery", "production", "worker", "heavy industry", "equipment"], ["industri", "manufaktur", "pabrik", "teknik", "mesin", "produksi", "pekerja", "peralatan"]),
    topic!(9, ["hobby", "hobi", "music", "musik", "guitar", "gitar", "piano", "camping", "berkemah", "fishing", "memancing", "gardening", "berkebun", "painting", "melukis", "game", "gaming", "photography", "fotografi", "reading", "membaca", "leisure", "rekreasi", "picnic", "piknik"], ["hobby", "leisure", "recreation", "free time", "fun", "relaxation", "activity", "weekend", "enjoyment"], ["hobi", "rekreasi", "waktu luang", "seru", "relaksasi", "aktivitas", "akhir pekan"]),
    topic!(8, ["pattern", "pola", "seamless", "mulus", "texture", "tekstur", "background", "latar", "wallpaper", "abstract", "abstrak", "gradient", "gradasi", "geometric", "geometris", "frame", "bingkai", "border", "banner", "template", "mockup", "logo", "badge", "label", "sticker", "stiker", "clipart", "element", "elemen", "set", "collection", "koleksi", "bundle", "doodle", "silhouette", "siluet", "font", "alphabet", "alfabet", "typography", "tipografi"], ["graphic", "design element", "decorative", "background", "creative", "modern", "artwork", "template", "graphic resource", "trendy"], ["grafis", "elemen desain", "dekoratif", "latar belakang", "kreatif", "modern", "karya seni", "templat", "sumber grafis", "trendi"]),
];

/// Punctuation that ends a clause of a subject/hint.
const CLAUSE_SEPARATORS: [char; 7] = [',', ';', ':', '|', '(', ')', '&'];

fn matches(subject_norm: &str, trigger: &str) -> bool {
    let padded = format!(" {subject_norm} ");
    let t = norm(trigger);
    if t.is_empty() {
        return false;
    }
    padded.contains(&format!(" {t} ")) || padded.contains(&format!(" {t}s ")) || padded.contains(&format!(" {t}es "))
}

/// Turn a raw filename/hint into a readable subject. Removes extensions, camera prefixes
/// (IMG_1234, DSC0001), long digit runs and separators.
pub fn clean_subject(raw: &str) -> String {
    let mut value = raw.trim().to_string();
    if let Some((stem, ext)) = value.rsplit_once('.') {
        let ext = ext.to_ascii_lowercase();
        if ["jpg", "jpeg", "png", "webp", "gif", "svg", "eps", "ai", "mp4", "mov", "tif", "tiff", "psd", "zip"].contains(&ext.as_str()) {
            value = stem.to_string();
        }
    }
    let value: String = value
        .chars()
        .map(|c| if c == '_' || c == '-' || c == '\\' || c == '/' || c == '.' || c == '+' { ' ' } else { c })
        .collect();
    value
        .split_whitespace()
        .filter(|w| {
            let lw = w.to_ascii_lowercase();
            let digits = w.chars().filter(|c| c.is_ascii_digit()).count();
            // Drop camera prefixes and tokens that are mostly digits (IDs, dates, counters).
            !(["img", "dsc", "dscn", "dcim", "pxl", "photo", "image", "vid", "copy", "final", "v1", "v2", "v3"].contains(&lw.as_str())
                || (digits >= 3 && digits * 2 >= w.chars().count()))
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn stop_word(word: &str, id: bool) -> bool {
    const EN: &[&str] = &["a", "an", "the", "and", "or", "with", "without", "on", "in", "at", "of", "for", "from", "by", "to", "into", "onto", "is", "are", "be", "it", "as", "this", "that", "no", "not", "near", "nearby", "over", "under", "above", "below", "behind", "between", "next", "around", "through", "against", "during", "while", "up", "down", "out", "off", "isolated", "image", "illustration", "vector", "photo", "stock", "design", "beautiful", "cute", "simple", "very", "some", "many", "few", "its", "his", "her", "their"];
    const ID: &[&str] = &["dan", "atau", "dengan", "tanpa", "di", "ke", "dari", "yang", "untuk", "pada", "dalam", "oleh", "dekat", "antara", "sambil", "saat", "sedang", "akan", "juga", "tidak", "bukan", "sebuah", "seorang", "gambar", "ilustrasi", "vektor", "foto", "desain", "indah", "lucu", "sederhana", "ini", "itu", "sangat", "para"];
    if id { ID.contains(&word) } else { EN.contains(&word) }
}

/// Words that describe rather than name: colours, materials, common adjectives. In English
/// they precede the noun ("pink flower"), in Indonesian they follow it ("bunga merah").
fn modifier(word: &str, id: bool) -> bool {
    const EN: &[&str] = &["red", "orange", "yellow", "green", "blue", "purple", "violet", "pink", "brown", "black", "white", "gray", "grey", "gold", "golden", "silver", "beige", "turquoise", "colorful", "colourful", "pastel", "dark", "light", "bright", "neon", "wooden", "wood", "metal", "metallic", "glass", "plastic", "paper", "stone", "concrete", "leather", "cotton", "ceramic", "fresh", "old", "new", "modern", "vintage", "retro", "small", "big", "large", "tiny", "little", "young", "happy", "abstract", "wild", "organic", "minimal", "minimalist", "flat", "cartoon", "hot", "cold", "frozen", "empty", "traditional", "aerial", "night", "summer", "winter", "spring", "autumn"];
    const ID: &[&str] = &["merah", "oranye", "jingga", "kuning", "hijau", "biru", "ungu", "pink", "coklat", "cokelat", "hitam", "putih", "abu", "emas", "perak", "kayu", "logam", "kaca", "plastik", "kertas", "batu", "segar", "tua", "baru", "modern", "antik", "kecil", "besar", "muda", "bahagia", "abstrak", "liar", "organik", "minimalis", "panas", "dingin", "kosong", "tradisional", "malam"];
    if id { ID.contains(&word) } else { EN.contains(&word) }
}

/// Every word / phrase the dictionary knows (triggers + output terms of all topics),
/// built once. Used to decide whether a two-word phrase from the subject is meaningful.
struct Lexicon {
    words: HashSet<String>,
    phrases: HashSet<String>,
}

static LEXICON: LazyLock<Lexicon> = LazyLock::new(|| {
    let mut words = HashSet::new();
    let mut phrases = HashSet::new();
    for t in TOPICS {
        for term in t.triggers.iter().chain(t.en).chain(t.id) {
            let n = norm(term);
            if n.contains(' ') { phrases.insert(n); } else { words.insert(n); }
        }
    }
    Lexicon { words, phrases }
});

/// A known naming word (noun-like): in the dictionary, tolerating plural "s"/"es".
fn known_noun(word: &str, id: bool) -> bool {
    if modifier(word, id) {
        return false;
    }
    let w = &LEXICON.words;
    w.contains(word)
        || word.strip_suffix("es").is_some_and(|s| w.contains(s))
        || word.strip_suffix('s').is_some_and(|s| w.contains(s))
}

/// Is "a b" a phrase a buyer would actually search? Accept dictionary phrases, a modifier
/// attached to its head word, or a compound whose head is a known noun. Rejects pairs such
/// as "fluffy white" (head is a colour) or "flower isolated".
fn meaningful_pair(a: &str, b: &str, id: bool) -> bool {
    if stop_word(a, id) || stop_word(b, id) || a.chars().count() < 2 || b.chars().count() < 2 {
        return false;
    }
    if LEXICON.phrases.contains(&format!("{a} {b}")) {
        return true;
    }
    // English head is the last word, Indonesian head is the first.
    let (head, other) = if id { (a, b) } else { (b, a) };
    if modifier(head, id) {
        return false;
    }
    modifier(other, id) || known_noun(head, id)
}

fn asset_label(asset: &str, id: bool) -> &'static str {
    match (asset, id) {
        ("vector", false) => "vector illustration",
        ("illustration", false) => "illustration",
        ("video", false) => "video footage",
        ("3d", false) => "3D render",
        ("photo", false) => "photo",
        ("vector", true) => "ilustrasi vektor",
        ("illustration", true) => "ilustrasi",
        ("video", true) => "rekaman video",
        ("3d", true) => "render 3D",
        _ => "foto",
    }
}

fn style_label(style: &str, id: bool) -> &'static str {
    match (style, id) {
        ("minimal", false) => "minimalist",
        ("realistic", false) => "realistic",
        ("flat", false) => "flat design",
        ("line-art", false) => "line art",
        ("watercolor", false) => "watercolor",
        ("3d-style", false) => "3D style",
        ("abstract", false) => "abstract",
        ("cartoon", false) => "cartoon",
        ("minimal", true) => "minimalis",
        ("realistic", true) => "realistis",
        ("flat", true) => "desain flat",
        ("line-art", true) => "seni garis",
        ("watercolor", true) => "cat air",
        ("3d-style", true) => "gaya 3D",
        ("abstract", true) => "abstrak",
        ("cartoon", true) => "kartun",
        _ => "",
    }
}

fn background_label(bg: &str, id: bool) -> &'static str {
    match (bg, id) {
        ("transparent", false) => "transparent background",
        ("white", false) => "white background",
        ("black", false) => "black background",
        ("gradient", false) => "gradient background",
        ("solid", false) => "solid background",
        ("transparent", true) => "latar transparan",
        ("white", true) => "latar putih",
        ("black", true) => "latar hitam",
        ("gradient", true) => "latar gradasi",
        ("solid", true) => "latar polos",
        _ => "",
    }
}

fn orientation_keyword(o: &str, id: bool) -> &'static str {
    match (o, id) {
        ("portrait" | "vertical", false) => "vertical",
        ("landscape" | "horizontal", false) => "horizontal",
        ("square", false) => "square",
        ("portrait" | "vertical", true) => "vertikal",
        ("landscape" | "horizontal", true) => "horizontal",
        ("square", true) => "persegi",
        _ => "",
    }
}

/// Build metadata from text only. `hint` takes precedence over `filename`.
pub fn generate(hint: &str, filename: &str, options: &Options) -> Metadata {
    let id = options.is_id();
    let asset = options.asset_type();
    let mut warnings = vec![if id {
        "Mesin lokal tidak melihat gambar — cocokkan setiap keyword dengan aset.".to_string()
    } else {
        "Local engine cannot see the image — verify every keyword against the asset.".to_string()
    }];

    let mut subject = clean_subject(hint);
    if subject.is_empty() {
        subject = clean_subject(filename);
    }
    let subject_known = !subject.is_empty();
    if !subject_known {
        warnings.push(if id {
            "Nama file tidak deskriptif. Isi kolom petunjuk agar hasil relevan.".to_string()
        } else {
            "Filename is not descriptive. Fill in the hint for relevant results.".to_string()
        });
        subject = if id { "aset tanpa judul".into() } else { "untitled asset".into() };
    }

    let style = style_label(&options.style, id);
    let bg = background_label(&options.background, id);
    let label = asset_label(asset, id);
    let subj_norm = norm(&subject);

    // Title: "<subject> <style> <asset label> on <background>" — each part only if not already present.
    let mut title = subject.clone();
    if !style.is_empty() && !subj_norm.contains(&norm(style)) {
        title = if id { format!("{title} bergaya {style}") } else { format!("{style} {title}") };
    }
    if asset != "photo" && !subj_norm.contains(&norm(label)) {
        title = format!("{title} {label}");
    }
    if !bg.is_empty() && !subj_norm.contains(&norm(bg)) {
        title = if id { format!("{title} dengan {bg}") } else { format!("{title} on {bg}") };
    }

    let kind = if label == "photo" || label == "foto" { if id { "foto" } else { "photo" } } else { label };
    let description = if id {
        format!("{} yang menampilkan {}{}.", capitalize(kind), subject, if bg.is_empty() { String::new() } else { format!(" dengan {bg}") })
    } else {
        format!("{} of {}{}.", capitalize(kind), subject, if bg.is_empty() { String::new() } else { format!(" on {bg}") })
    };

    // Keywords, in relevance order: subject phrase → bigrams → single words → topic terms → attributes.
    let mut keywords: Vec<String> = Vec::new();
    // Keywords are built from a brand-free subject so a brand cannot take part in a phrase
    // ("nike running" would otherwise consume "running" and hide "running shoes").
    // The title keeps the original wording; `sanitize` cleans it and warns the user.
    let kw_subject = strip_trademarks(&subject, id).0;
    let kw_norm = norm(&kw_subject);
    let content: Vec<String> = if subject_known {
        kw_norm.split_whitespace().filter(|w| !stop_word(w, id) && w.chars().count() > 1).map(String::from).collect()
    } else {
        Vec::new()
    };
    if subject_known {
        // Phrases never span punctuation: "no filename line, mountain lake" must not yield
        // "line mountain". Each clause is tokenised on its own.
        for clause in kw_subject.split(CLAUSE_SEPARATORS) {
            let tokens: Vec<String> = norm(clause).split_whitespace().map(String::from).collect();
            // A short, fully meaningful clause is itself a good long-tail phrase ("red rose bouquet").
            if tokens.len() == 3 && tokens.windows(2).all(|p| meaningful_pair(&p[0], &p[1], id)) {
                keywords.push(tokens.join(" "));
            }
            // Greedy non-overlapping bigrams: "blue sky white clouds" → "blue sky", "white clouds"
            // (skips the meaningless middle pair "sky white").
            let mut last_used: Option<usize> = None;
            for (i, pair) in tokens.windows(2).enumerate() {
                if last_used.is_none_or(|j| i > j + 1) && meaningful_pair(&pair[0], &pair[1], id) {
                    keywords.push(format!("{} {}", pair[0], pair[1]));
                    last_used = Some(i);
                }
            }
        }
    }
    keywords.extend(content.iter().map(|w| w.to_string()));

    // Topic expansion comes only from the main subject — the first clause, before any
    // punctuation ("running shoes on wooden floor" in "…, smartphone nearby"). A side noun
    // in a later clause still appears as its own keyword but does not drag in a whole topic
    // (otherwise "smartphone" adds software/data/network to a photo of shoes).
    // If the main clause matches no topic, fall back to the whole subject so assets named
    // like "studio shot, red rose" still get supporting keywords.
    let main_norm = kw_subject
        .split(CLAUSE_SEPARATORS)
        .map(norm)
        .find(|c| !c.is_empty())
        .unwrap_or_default();
    let topic_hits = |scope: &str| -> Vec<&'static Topic> {
        TOPICS.iter().filter(|t| t.triggers.iter().any(|tr| matches(scope, tr))).collect()
    };
    let mut hits = topic_hits(&main_norm);
    if hits.is_empty() {
        hits = topic_hits(&kw_norm);
    }
    let mut category = hits.first().map_or(0, |t| t.category);
    for topic in hits {
        keywords.extend((if id { topic.id } else { topic.en }).iter().map(|s| s.to_string()));
    }
    if category == 0 {
        category = match asset {
            "vector" | "illustration" | "3d" => 8,
            _ => 12,
        };
        warnings.push(if id {
            "Topik tidak dikenali kamus lokal; keyword pendukung terbatas. Pertimbangkan mode AI.".to_string()
        } else {
            "Topic not in the local dictionary; few supporting keywords. Consider AI mode.".to_string()
        });
    }
    // Orientation is a useful search filter only for photos/footage.
    let orientation = if matches!(asset, "photo" | "video") { orientation_keyword(&options.orientation, id) } else { "" };
    for attr in [style, bg, orientation, label] {
        if !attr.is_empty() {
            keywords.push(attr.to_string());
        }
    }
    match (asset, id) {
        ("vector", false) => keywords.extend(["vector", "illustration", "graphic", "clip art", "editable"].map(String::from)),
        ("vector", true) => keywords.extend(["vektor", "ilustrasi", "grafis", "dapat diedit"].map(String::from)),
        ("illustration", false) => keywords.extend(["illustration", "artwork", "drawing"].map(String::from)),
        ("illustration", true) => keywords.extend(["ilustrasi", "karya seni", "gambar"].map(String::from)),
        ("video", false) => keywords.extend(["footage", "video", "motion", "4k"].map(String::from)),
        ("video", true) => keywords.extend(["rekaman", "video", "gerakan"].map(String::from)),
        ("3d", false) => keywords.extend(["3d", "render", "3d illustration", "cgi"].map(String::from)),
        ("3d", true) => keywords.extend(["3d", "render", "ilustrasi 3d"].map(String::from)),
        (_, false) => keywords.extend(["photography"].map(String::from)),
        (_, true) => keywords.extend(["fotografi"].map(String::from)),
    }
    if options.ai_generated {
        keywords.push(if id { "dibuat dengan ai".into() } else { "generative ai".into() });
    }

    sanitize(&title, &description, keywords, category, options, "local", "rules-v2", warnings)
}

fn capitalize(s: &str) -> String {
    let mut c = s.chars();
    match c.next() {
        Some(f) => f.to_uppercase().collect::<String>() + c.as_str(),
        None => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn en(asset: &str) -> Options {
        Options { language: "en".into(), asset_type: asset.into(), keyword_target: 49, title_max: 70, ..Default::default() }
    }

    #[test]
    fn strips_extension_and_camera_noise() {
        assert_eq!(clean_subject("blue-clouds.png"), "blue clouds");
        assert_eq!(clean_subject("IMG_20240101_123456.jpg"), "");
        assert_eq!(clean_subject("red_rose_bouquet_0042.eps"), "red rose bouquet");
    }

    #[test]
    fn flower_vector_gets_category_and_rich_keywords() {
        let m = generate("pink flower isolated on white background", "", &en("vector"));
        assert_eq!(m.category_id, 14);
        assert!(m.keywords.len() >= 20, "got {:?}", m.keywords);
        assert!(m.keywords.iter().any(|k| k == "pink flower"));
        assert!(m.title.chars().count() <= 70);
        assert!(!m.title.ends_with("..."));
    }

    #[test]
    fn bigrams_do_not_overlap_and_garbage_names_add_no_keywords() {
        let m = generate("blue sky white clouds", "", &en("photo"));
        assert!(m.keywords.iter().any(|k| k == "white clouds"));
        assert!(!m.keywords.iter().any(|k| k == "sky white"));
        let m = generate("", "IMG_0001.jpg", &en("photo"));
        assert!(!m.keywords.iter().any(|k| k.contains("untitled")));
    }

    #[test]
    fn plural_triggers_match() {
        let m = generate("three cats sleeping", "", &en("photo"));
        assert_eq!(m.category_id, 1);
        assert!(m.keywords.iter().any(|k| k == "feline"));
    }

    #[test]
    fn falls_back_to_filename_and_warns_on_garbage() {
        let m = generate("", "DSC_0001.jpg", &en("photo"));
        assert!(m.warnings.iter().any(|w| w.contains("hint")));
        let m = generate("", "ketupat_lebaran.eps", &Options { language: "id".into(), asset_type: "vector".into(), ..Default::default() });
        assert_eq!(m.category_id, 15);
        assert!(m.keywords.iter().any(|k| k == "lebaran"));
    }

    #[test]
    fn indonesian_output_is_indonesian() {
        let m = generate("kucing oranye tidur di sofa", "", &Options { language: "id".into(), asset_type: "photo".into(), ..Default::default() });
        assert!(m.keywords.iter().any(|k| k == "hewan peliharaan"));
        assert!(m.description.starts_with("Foto"));
    }

    #[test]
    fn phrases_are_meaningful_and_never_cross_punctuation() {
        let m = generate("blue sky with fluffy white clouds", "", &en("photo"));
        assert!(m.keywords.iter().any(|k| k == "blue sky"));
        assert!(m.keywords.iter().any(|k| k == "white clouds"), "{:?}", m.keywords);
        assert!(!m.keywords.iter().any(|k| k == "fluffy white"), "{:?}", m.keywords);

        let m = generate("pink flower isolated on white background", "", &en("vector"));
        assert!(!m.keywords.iter().any(|k| k == "pink flower white background"), "{:?}", m.keywords);
        assert!(m.keywords.iter().any(|k| k == "white background"));

        let m = generate("old boat, mountain lake", "", &en("photo"));
        assert!(!m.keywords.iter().any(|k| k == "boat mountain"), "{:?}", m.keywords);
        assert!(m.keywords.iter().any(|k| k == "mountain lake"), "{:?}", m.keywords);

        let m = generate("red rose bouquet", "", &en("photo"));
        assert!(m.keywords.iter().any(|k| k == "red rose bouquet"), "{:?}", m.keywords);
    }

    #[test]
    fn function_words_and_unrelated_topics_are_left_out() {
        let m = generate("Nike running shoes on wooden floor, iphone nearby", "", &en("photo"));
        assert_eq!(m.title, "Running shoes on wooden floor, smartphone nearby");
        assert!(m.keywords.iter().any(|k| k == "smartphone"), "{:?}", m.keywords);
        assert!(!m.keywords.iter().any(|k| k == "nearby"), "{:?}", m.keywords);
        assert!(m.keywords.iter().any(|k| k == "running shoes"), "{:?}", m.keywords);
        assert!(m.keywords.iter().any(|k| k == "wooden floor"), "{:?}", m.keywords);
        // A side noun in a later clause keeps its keyword but not its whole topic.
        assert!(!m.keywords.iter().any(|k| k == "software" || k == "data"), "{:?}", m.keywords);
        assert_eq!(m.category_id, 12);
        // Shoes are fashion, not beauty/cosmetics.
        assert!(!m.keywords.iter().any(|k| k == "beauty" || k == "cosmetics"), "{:?}", m.keywords);
    }

    #[test]
    fn topic_falls_back_to_whole_subject_when_main_clause_is_unknown() {
        let m = generate("studio shot, red rose", "", &en("photo"));
        assert_eq!(m.category_id, 14, "{:?}", m.keywords);
        assert!(m.keywords.iter().any(|k| k == "floral"), "{:?}", m.keywords);
    }

    #[test]
    fn indonesian_modifier_follows_noun() {
        let m = generate("kucing oranye tidur di sofa", "", &Options { language: "id".into(), asset_type: "photo".into(), ..Default::default() });
        assert!(m.keywords.iter().any(|k| k == "kucing oranye"), "{:?}", m.keywords);
    }

    #[test]
    fn keyword_limits_hold() {
        let m = generate("business team meeting in modern office with laptop chart and coffee", "", &en("photo"));
        assert!(m.keywords.len() <= 49);
    }
}
