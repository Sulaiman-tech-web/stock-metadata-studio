# Stock Metadata Studio v0.3

Aplikasi lokal untuk membuat **judul, deskripsi, 49 keyword, dan kategori** aset microstock, lalu mengekspornya ke **CSV upload massal Adobe Stock, Freepik, dan Vecteezy**.

- **Mode AI Vision:** AI melihat pratinjau gambar. Pilih Google Gemini, OpenAI, atau Anthropic Claude dengan API key Anda sendiri.
- **Mode Lokal:** offline dan gratis, memakai kamus ±50 topik (EN/ID). Mode ini tidak melihat gambar.
- Drag & drop banyak file sekaligus: JPG/PNG/WEBP, SVG, video MP4/MOV (frame diambil otomatis), dan EPS/AI yang dipasangkan dengan JPG pratinjau bernama sama.
- Editor keyword: drag untuk mengurutkan, × untuk menghapus, tempel daftar keyword sekaligus.
- Merek dagang (Nike, Disney, iPhone, dll.) otomatis dibuang dari judul, deskripsi, dan keyword, atau diganti istilah umum bila ada (iPhone → smartphone). Untuk aset editorial, ketik ulang manual di editor. Duplikat dan variasi kapitalisasi dirapikan.
- Hasil tersimpan otomatis, jadi tidak hilang saat aplikasi ditutup.
- **Aplikasi desktop Windows** (jendela sendiri, ikon, installer, Start Menu) — tidak perlu membuka browser.

## Cara menjalankan

### Windows — aplikasi desktop (disarankan)
Unduh dari halaman Releases / folder `dist`:

- **`StockMetadataStudio-Setup-0.3.1.exe`** — installer. Tidak butuh hak Administrator; terpasang di `%LOCALAPPDATA%\Programs\Stock Metadata Studio`, membuat shortcut Start Menu (opsional Desktop) dan bisa di-uninstall dari *Settings → Apps*.
- **`StockMetadataStudio-Portable-0.3.1.zip`** — tanpa instal. Ekstrak, lalu jalankan `StockMetadataStudio.exe` (biarkan `WebView2Loader.dll` di folder yang sama).

Aplikasi terbuka di jendela sendiri. Server internal hanya mendengarkan `127.0.0.1` (port 47821, otomatis geser bila terpakai) dan berhenti saat jendela ditutup. Hanya satu instance yang bisa berjalan.

Kebutuhan: Windows 10/11 64-bit dengan **Microsoft Edge WebView2 Runtime** (sudah bawaan di Windows 11 dan sebagian besar Windows 10). Jika belum ada, installer menawarkan link unduhannya; versi portable akan membuka aplikasi di browser sebagai cadangan.

Lokasi data:
| Data | Lokasi |
|---|---|
| Pengaturan & API key | `%APPDATA%\StockMetadataStudio\stock_metadata_studio.config.json` (config lama di folder EXE dipindah otomatis) |
| Hasil metadata & cache WebView | `%LOCALAPPDATA%\StockMetadataStudio\WebView2` |

Mode browser lama tetap ada: `StockMetadataStudio.exe --browser` (membuka `http://127.0.0.1:3000` di browser default).

> Windows SmartScreen bisa memperingatkan karena EXE tidak ditandatangani (code signing berbayar). Pilih **More info → Run anyway**, atau build sendiri dari source.

### Dari source (Windows/macOS/Linux)
Butuh Rust stable (https://rust-lang.org/tools/install/).
```bash
cargo run --release
```

## Alur kerja

1. **Pengaturan AI** (ikon ⚙): pilih penyedia, tempel API key, lalu tekan **Tes koneksi**.
   - Gemini: https://aistudio.google.com/apikey (ada kuota gratis)
   - OpenAI: https://platform.openai.com/api-keys
   - Claude: https://console.anthropic.com/settings/keys
2. Seret file ke panel kiri. Untuk vektor, sertakan `nama.eps` **dan** `nama.jpg`.
3. Atur bahasa, jumlah keyword, keyword wajib (misalnya nama lokasi), dan tandai jika aset dibuat dengan AI.
4. Tekan **Generate metadata**. Proses berjalan paralel (default 3) dengan retry otomatis saat kena rate limit.
5. Tinjau tiap aset. Isi **Petunjuk** untuk fakta yang tidak terlihat (lokasi, spesies, nama acara), lalu tekan **↻ Ulangi**.
6. Pilih format, lalu **Unduh CSV** dan upload ke portal kontributor.

## Format CSV

| Format | Kolom | Catatan |
|---|---|---|
| Adobe Stock | `Filename,Title,Keywords,Category,Releases` | Category berupa ID angka 1–21. Tanpa BOM. |
| Freepik | `Filename;Title;Keywords;Prompt;Model` | Pemisah titik koma. Prompt/Model untuk konten AI; prompt kosong diisi dari deskripsi. |
| Vecteezy | `Filename,Title,Description,Keywords,License` | License `pro`/`free`. |
| Semua kolom | Filename, Title, Description, Keywords, jumlah, kategori | Untuk Excel (dengan BOM, aman dari formula injection). |

**Filename harus sama persis dengan file yang diupload.** Format template platform bisa berubah, jadi cocokkan dengan contoh CSV terbaru di portal kontributor sebelum upload massal pertama.

## Biaya & privasi

- Mode AI mengirim pratinjau JPEG (maks. 1024 px) + prompt ke penyedia yang Anda pilih. Biaya ditagih oleh penyedia itu ke akun Anda.
- Model Gemini yang tersedia: `gemini-4-hydrogen` (terbaru), `gemini-4-carbon`/`gemini-4-neon` (penalaran berat), `gemini-3.8-flash` (**default**), `gemini-3.6-flash`, `gemini-3.5-flash-lite` (paling murah). Tombol **↻ Ambil daftar terbaru dari API** di Pengaturan AI menampilkan semua model ≥ 3.5 yang aktif di akun Anda, termasuk rilis setelah aplikasi ini dibuat. Gemini 1.x/2.x sudah dihentikan Google; config lama yang memakainya otomatis dipindah ke default.
- Untuk batch ratusan file, pakai model murah: `gemini-3.5-flash-lite`, `gpt-4.1-mini`, atau `claude-haiku-5-5`. Default Claude adalah `claude-opus-5-5` (paling akurat, lebih mahal).
- API key disimpan di file config lokal (Windows: `%APPDATA%\StockMetadataStudio\`; macOS/Linux: folder kerja, izin 0600) dan tidak pernah dikirim balik ke browser. **Jangan bagikan file ini.**
- Alternatif lewat environment variable: `GEMINI_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`.
- Server hanya menerima koneksi dari `127.0.0.1`/`localhost` dan menolak request dari situs lain (proteksi DNS rebinding/CSRF).

## Konfigurasi lanjutan (environment variable)

| Variabel | Fungsi |
|---|---|
| `PORT` | Port awal (default 3000 mode browser, 47821 aplikasi desktop; otomatis mencoba +1 s/d +9) |
| `NO_BROWSER=1` | Tidak membuka browser otomatis |
| `SMS_CONFIG` | Lokasi file pengaturan |
| `SMS_OPENAI_BASE_URL` | Endpoint yang kompatibel dengan OpenAI (OpenRouter, LM Studio, Ollama: `http://localhost:11434/v1`) |
| `SMS_GEMINI_BASE_URL`, `SMS_ANTHROPIC_BASE_URL` | Override endpoint (proxy/testing) |

## Pengembangan

```bash
cargo test                       # 23 unit test: sanitizer, mesin lokal, parser AI, CSV
cargo build --release            # binary native
cargo build --release --target x86_64-pc-windows-gnu   # .exe Windows dari Linux (butuh mingw-w64)
scripts/build-windows.sh         # exe + installer NSIS + ZIP portable ke dist/ (butuh mingw-w64 & nsis)
```

Struktur:
```
src/main.rs          HTTP server (Axum), routing, host guard, settings API
src/desktop.rs       Jendela desktop Windows (tao + WebView2), single-instance
src/ai.rs            Gemini / OpenAI / Claude: prompt, retry+backoff, parsing JSON
src/local_engine.rs  Mesin offline berbasis kamus topik
src/models.rs        Kategori Adobe, opsi, sanitizer (limit, dedup, trademark)
src/export.rs        Penulis CSV per platform
src/config.rs        Penyimpanan pengaturan (atomic write)
web/index.html       UI (vanilla JS, di-embed ke binary)
assets/              Ikon & resource Windows (versi, ikon EXE)
installer/           Skrip installer NSIS
```

## Batasan

- AI bisa salah. Tinjau setiap judul dan keyword sebelum submit; akurasi metadata adalah tanggung jawab kontributor.
- EPS/AI tanpa JPG pratinjau hanya dianalisis dari nama file/petunjuk.
- Hasil dari versi browser lama (v0.2) tidak otomatis pindah ke aplikasi desktop karena penyimpanannya terpisah; ekspor CSV dulu sebelum beralih. API key ikut pindah.
- Pratinjau gambar tidak disimpan saat aplikasi ditutup. Metadata tetap tersimpan, tapi untuk analisis ulang dengan gambar, seret file lagi.
- Bukan alat resmi Adobe/Freepik/Vecteezy dan tidak menjamin aset diterima.
