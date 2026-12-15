//! Per-platform limits. One table drives the CSV writer, the quality checker and the UI, so a
//! platform rule changes in exactly one place.
//!
//! Limits are conservative values from each contributor portal's public guidance (Dec 2026).
//! Portals change templates; the "custom" CSV format exists for that case.

use serde::Serialize;

#[derive(Debug, Serialize, Clone, Copy)]
pub struct Platform {
    pub id: &'static str,
    pub label: &'static str,
    /// Hard title limit (characters) — above this the upload is rejected/truncated.
    pub title_max: usize,
    /// Recommended title length (search snippets / reviewer guidance).
    pub title_recommended: usize,
    pub keywords_min: usize,
    pub keywords_max: usize,
    /// The platform shows/uses a separate description field.
    pub uses_description: bool,
    /// A CSV import exists. `false` = metadata is read from the file (IPTC/XMP) only.
    pub has_csv: bool,
    pub note: &'static str,
}

pub const PLATFORMS: &[Platform] = &[
    Platform {
        id: "adobe",
        label: "Adobe Stock",
        title_max: 200,
        title_recommended: 70,
        keywords_min: 5,
        keywords_max: 49,
        uses_description: false,
        has_csv: true,
        note: "Kategori angka 1–21. Kata penting di judul sebaiknya juga ada di keyword.",
    },
    Platform {
        id: "shutterstock",
        label: "Shutterstock",
        title_max: 200,
        title_recommended: 120,
        keywords_min: 7,
        keywords_max: 50,
        uses_description: false,
        has_csv: true,
        note: "Kolom Description = judul. Kategori dipetakan otomatis dari kategori Adobe.",
    },
    Platform {
        id: "freepik",
        label: "Freepik",
        title_max: 100,
        title_recommended: 80,
        keywords_min: 5,
        keywords_max: 50,
        uses_description: false,
        has_csv: true,
        note: "Pemisah titik koma. Prompt/Model untuk konten AI.",
    },
    Platform {
        id: "vecteezy",
        label: "Vecteezy",
        title_max: 200,
        title_recommended: 80,
        keywords_min: 5,
        keywords_max: 49,
        uses_description: true,
        has_csv: true,
        note: "Butuh deskripsi. License pro/free.",
    },
    Platform {
        id: "dreamstime",
        label: "Dreamstime",
        title_max: 100,
        title_recommended: 70,
        keywords_min: 5,
        keywords_max: 80,
        uses_description: true,
        has_csv: true,
        note: "Kategori Dreamstime diisi di portal (ID-nya berbeda dari Adobe). Lisensi: Free=0, W-EL=1, P-EL=1, SR-EL=0.",
    },
    Platform { id: "123rf", label: "123RF", title_max: 200, title_recommended: 100, keywords_min: 5, keywords_max: 50, uses_description: false, has_csv: true, note: "Kolom description = judul." },
    Platform {
        id: "pond5",
        label: "Pond5",
        title_max: 100,
        title_recommended: 70,
        keywords_min: 5,
        keywords_max: 50,
        uses_description: true,
        has_csv: true,
        note: "Harga dikosongkan (pakai default akun).",
    },
    Platform {
        id: "istock",
        label: "iStock / Getty (ESP)",
        title_max: 100,
        title_recommended: 70,
        keywords_min: 5,
        keywords_max: 50,
        uses_description: true,
        has_csv: false,
        note: "Tidak ada CSV: ESP membaca IPTC/XMP di file. Pakai Mode Folder → Tulis ke file.",
    },
];

pub fn get(id: &str) -> Option<&'static Platform> {
    PLATFORMS.iter().find(|p| p.id == id)
}

/// Shutterstock category names, mapped from the Adobe Stock category ID.
pub fn shutterstock_category(adobe_id: u8) -> &'static str {
    match adobe_id {
        1 => "Animals/Wildlife",
        2 => "Buildings/Landmarks",
        3 => "Business/Finance",
        4 | 7 => "Food and drink",
        5 | 11 | 14 => "Nature",
        8 => "Backgrounds/Textures",
        9 | 18 => "Sports/Recreation",
        10 => "Industrial",
        12 | 13 => "People",
        15 => "Religion",
        16 => "Science",
        19 => "Technology",
        20 => "Transportation",
        21 => "Parks/Outdoor",
        _ => "Miscellaneous",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_unique_and_limits_sane() {
        for (i, p) in PLATFORMS.iter().enumerate() {
            assert!(PLATFORMS[i + 1..].iter().all(|q| q.id != p.id), "duplicate {}", p.id);
            assert!(p.title_recommended <= p.title_max);
            assert!(p.keywords_min < p.keywords_max);
        }
        assert!(get("shutterstock").is_some());
        assert!(get("nope").is_none());
    }

    #[test]
    fn every_adobe_category_maps() {
        for (id, _, _) in crate::models::ADOBE_CATEGORIES {
            assert_ne!(shutterstock_category(id), "");
        }
    }
}
