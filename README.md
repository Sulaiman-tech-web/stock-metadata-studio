# Stock Metadata Studio v0.9

Aplikasi lokal untuk membuat **judul, deskripsi, 49 keyword, dan kategori** aset microstock, lalu mengirimnya ke portal lewat **CSV upload massal** atau **metadata yang ditulis langsung ke file** (IPTC/XMP).

- **8 platform:** Adobe Stock, Shutterstock, Freepik, Vecteezy, Dreamstime, 123RF, Pond5 (CSV) dan iStock/Getty ESP (lewat metadata di file). Ada **template CSV kustom** untuk platform lain atau saat format portal berubah.
- **Mode Folder:** buka folder aset, lalu app membaca file langsung dari disk. EPS/AI otomatis dipasangkan dengan JPG pratinjau bernama sama. Metadata yang sudah ada di file bisa dipakai ulang tanpa memanggil AI.
- **Tulis ke file:** judul, deskripsi, dan keyword ditulis sebagai IPTC + XMP ke JPG/PNG asli. Data gambar, EXIF, hak cipta, dan profil warna tidak diubah; hasilnya diverifikasi dulu sebelum file diganti.
- **Cek kualitas per platform:** skor 0–100 per aset (batas judul/keyword, merek dagang, keyword spam, bentuk tunggal/jamak ganda, kata judul yang belum ada di keyword) ditambah deteksi **judul kembar, keyword ≥80% sama, dan gambar yang sangat mirip** (risiko ditolak sebagai *similar content*).
- **📈 Belajar dari aset terlaris:** muat laporan penjualan (CSV) dari portal mana pun. AI meniru gaya judul yang laku dan mendahulukan keyword yang laku, hanya bila cocok dengan gambarnya. Kolom dikenali otomatis dan bisa diatur manual; laporan tanpa keyword bisa dilengkapi dengan CSV metadata lama. Hanya untuk mesin AI dan aset yang punya pratinjau.
- **⟳ Pembaruan otomatis:** aplikasi memberi tahu saat ada versi baru. Satu klik untuk mengunduh, memasang tanpa uninstall, lalu terbuka lagi dengan pekerjaan dan pengaturan yang sama.
- **🌙 Mode batch (±50% lebih murah):** kirim ratusan aset sekaligus ke Batch API Gemini, OpenAI, atau Claude. Hasil datang belakangan (paling lama 24 jam), dan aplikasi boleh ditutup. Hasil diambil otomatis saat aplikasi terbuka. Penyedia cadangan tidak dipakai di mode ini.
- **Tinjau cepat:** tinjau aset satu per satu dari keyboard dengan gambar besar, yang paling berisiko dulu; `Enter` setujui, `R` ulangi AI, `E` edit.
- **Batch besar & hemat:** ribuan aset tersimpan di disk (bukan localStorage), pratinjau tidak hilang saat app ditutup, gambar ke AI 768 px (token gambar Gemini ~4× lebih sedikit dibanding 1024 px), **token nyata dari respons API** + estimasi biaya, dan paralel otomatis turun saat kena rate limit.
- **Edit massal & preset:** tambah/hapus keyword, set kategori atau petunjuk untuk aset yang sedang tampil; simpan pengaturan per niche sebagai preset.
- **10 penyedia AI Vision** dengan API key Anda sendiri: Google Gemini, OpenAI, Anthropic Claude, **Meta Muse (Muse Spark)**, OpenRouter, xAI Grok, Mistral, Groq, **Ollama (lokal, gratis)**, dan endpoint kustom OpenAI-compatible (LM Studio, vLLM). Atau **Mode Lokal** (offline, gratis, tidak melihat gambar).
- **Penyedia cadangan:** pilih hingga 2 cadangan. Bila penyedia utama kena rate limit, kuota habis, down, atau key ditolak, aset otomatis diproses cadangan dan diberi catatan "Dibuat oleh cadangan …".
- **Aplikasi desktop Windows** (jendela sendiri, installer, Start Menu).
- Merek dagang (Nike, Disney, iPhone, dll.) otomatis dibuang dari judul, deskripsi, dan keyword, atau diganti istilah umum bila ada (iPhone → smartphone). Untuk aset editorial, ketik ulang manual di editor.

## Cara menjalankan

### Windows — aplikasi desktop (disarankan)
Unduh dari folder [`releases/v0.10.0`](releases/v0.10.0):

- **`StockMetadataStudio-Setup-0.10.0.exe`** — installer. Tidak butuh hak Administrator; terpasang di `%LOCALAPPDATA%\Programs\Stock Metadata Studio`, membuat shortcut Start Menu (opsional Desktop) dan bisa di-uninstall dari *Settings → Apps*.
- **`StockMetadataStudio-Portable-0.10.0.zip`** — tanpa instal. Ekstrak, lalu jalankan `StockMetadataStudio.exe` (biarkan `WebView2Loader.dll` di folder yang sama).

Aplikasi terbuka di jendela sendiri. Server internal hanya mendengarkan `127.0.0.1` (port 47821, otomatis geser bila terpakai) dan berhenti saat jendela ditutup. Hanya satu instance yang bisa berjalan.

Kebutuhan: Windows 10/11 64-bit dengan **Microsoft Edge WebView2 Runtime** (sudah bawaan di Windows 11 dan sebagian besar Windows 10). Jika belum ada, installer menawarkan link unduhannya; versi portable akan membuka aplikasi di browser sebagai cadangan.

**Pembaruan.** Mulai v0.9.0, aplikasi yang dipasang lewat installer memperbarui dirinya sendiri. Saat dibuka (dan tiap 6 jam) aplikasi membaca `update.json` di situs GitHub Pages proyek ini; tidak ada data Anda yang dikirim. Installer diunduh, dicek SHA-256-nya, lalu dipasang. Bila gagal, versi lama tetap dipakai. Dari v0.8.0 atau lebih lama, jalankan installer baru sekali saja; versi lama tidak perlu di-uninstall. Versi portable hanya memberi tahu dan membuka halaman unduhan.

Lokasi data:
| Data | Lokasi |
|---|---|
| Pengaturan & API key | `%APPDATA%\StockMetadataStudio\stock_metadata_studio.config.json` (config lama di folder EXE dipindah otomatis) |
| Workspace (aset, metadata, preset) | `%LOCALAPPDATA%\StockMetadataStudio\workspace.json` |
| Cache pratinjau & thumbnail | `%LOCALAPPDATA%\StockMetadataStudio\previews`, `thumbs` (dibersihkan otomatis untuk aset yang dihapus) |
| Cache WebView | `%LOCALAPPDATA%\StockMetadataStudio\WebView2` |

Mode browser lama tetap ada: `StockMetadataStudio.exe --browser` (membuka `http://127.0.0.1:3000` di browser default).

> Windows SmartScreen bisa memperingatkan karena EXE tidak ditandatangani (code signing berbayar). Pilih **More info → Run anyway**, atau build sendiri dari source.

### Merilis versi baru
Naikkan versi di `Cargo.toml`, `webapp/wasm/Cargo.toml`, `assets/app.rc` dan `web/index.html`, jalankan `scripts/build-windows.sh`, lalu simpan installer, ZIP, `SHA256SUMS` dan `notes.txt` (satu perubahan per baris) di `releases/v<versi>/`. Setelah masuk ke `main`, situs menerbitkan `update.json` dan semua aplikasi terpasang menawarkannya. Untuk menandatangani kode, isi `SMS_SIGN` dengan path absolut program yang menandatangani file pada argumennya; aplikasi, uninstaller, dan installer ditandatangani otomatis.

### Dari source (Windows/macOS/Linux)
Butuh Rust stable (https://rust-lang.org/tools/install/).
```bash
cargo run --release
```

### Versi web (browser, tanpa instalasi)
Aplikasi yang sama juga berjalan sebagai **website statis**. UI-nya sama, dan logika intinya (penyedia AI, mesin lokal, cek kualitas, CSV, IPTC/XMP, pratinjau) adalah kode Rust yang sama, di-compile ke WebAssembly. Tidak ada server backend:

- **API key, antrean, metadata dan pratinjau disimpan di browser pengguna** (IndexedDB). Permintaan AI dikirim langsung dari browser ke penyedia pilihan pengguna dengan key miliknya sendiri. Tombol *Hapus semua data di browser ini* ada di footer.
- **Mode Folder** (pindai folder, tulis IPTC/XMP langsung ke file) memakai File System Access API: **Chrome/Edge desktop**. Di Firefox/Safari, seret file lewat tab File. *Tulis ke file* lalu mengunduh salinan JPG/PNG bermetadata sebagai ZIP.
- **Video HEVC/H.265, ProRes, DNxHD, CineForm, Animation dll. dibaca langsung di browser.** Pemutar bawaan browser dicoba dulu. Bila codec-nya tidak didukung, decoder FFmpeg kecil (WebAssembly, ±1,2 MB terkompresi, `webapp/video`) diunduh sekali. Beberapa momen dalam video dibandingkan, lalu frame dengan gambar paling lengkap yang dipakai (animasi sering dimulai dari latar kosong). File tidak diunggah dan tidak dimuat utuh ke RAM.
- **Tidak ada Ghostscript di browser.** EPS/AI memakai thumbnail tersemat (atau JPG bernama sama); aplikasi desktop bisa merender penuh.
- **CORS:** Gemini (diuji), OpenAI, Claude (header `anthropic-dangerous-direct-browser-access`) dan OpenRouter menerima panggilan langsung dari browser. Penyedia yang menolak akan menampilkan pesan "menolak akses langsung dari website (CORS)": pilih penyedia lain atau pakai aplikasi desktop. Ollama lokal perlu `OLLAMA_ORIGINS=<alamat situs>`.

Build dan coba lokal:
```bash
rustup target add wasm32-unknown-unknown
cargo install wasm-bindgen-cli --version 0.2.100 --locked
scripts/build-web.sh                       # → dist/web (±1,7 MB)
python3 -m http.server -d dist/web 8080    # buka http://localhost:8080
```
`dist/web` bisa di-host di mana saja (GitHub Pages, Cloudflare Pages, Netlify). Workflow `.github/workflows/web.yml` membangun dan menguji setiap PR, lalu men-deploy ke **GitHub Pages** setiap kali `main` berubah. Aktifkan sekali di *Settings → Pages → Source: GitHub Actions*. `webapp/_headers` memberi header keamanan (CSP, anti-iframe) di Cloudflare Pages/Netlify. Di GitHub Pages, CSP dipasang lewat tag `<meta>`.

**Cloudflare Workers:** hubungkan repo ini dengan deploy command `npx wrangler deploy` dan build command kosong. `wrangler.jsonc` menjalankan `scripts/build-cloudflare.sh`, lalu men-deploy `dist/web`. Jangan men-deploy folder `web/`: itu UI desktop yang butuh server lokal.

## Penyedia AI

| Penyedia | Model default | Key | Catatan |
|---|---|---|---|
| Google Gemini | `gemini-3.8-flash` | [aistudio.google.com/apikey](https://aistudio.google.com/apikey) | Ada kuota gratis |
| OpenAI | `gpt-6-luna` | [platform.openai.com/api-keys](https://platform.openai.com/api-keys) | GPT-4o/4.1 dimatikan 14 Jan 2027 |
| Anthropic Claude | `claude-opus-5-6` | [console.anthropic.com](https://console.anthropic.com/settings/keys) | Haiku 5.5 untuk batch murah |
| **Meta Muse** | `muse-spark-1.3` | [dev.meta.ai](https://dev.meta.ai) | Meta Model API, `https://api.meta.ai/v1`. `muse-ember-1.1` untuk batch murah. Ketersediaan berbeda per negara |
| OpenRouter | `openai/gpt-6-luna` | [openrouter.ai/keys](https://openrouter.ai/keys) | Daftar model hanya menampilkan yang menerima gambar |
| xAI Grok | `grok-4.7` | [console.x.ai](https://console.x.ai) | `grok-4.3` lebih murah |
| Mistral | `mistral-large-4` | [console.mistral.ai](https://console.mistral.ai/api-keys) | `mistral-small-latest` untuk batch murah |
| Groq | `qwen/qwen3.8-27b` | [console.groq.com/keys](https://console.groq.com/keys) | Sangat cepat |
| Ollama (lokal) | `qwen3-vl` | tidak perlu | `ollama pull qwen3-vl`, endpoint bisa diubah |
| Endpoint kustom | — | opsional | Endpoint OpenAI Chat Completions apa pun |

Daftar model diverifikasi Desember 2026. Saat pertama kali dibuka, v0.5.2 memindahkan default lama dan model yang sudah atau segera dimatikan penyedia ke penggantinya; model lain yang Anda pilih sendiri tidak diubah (Ollama juga tidak). Untuk rilis yang lebih baru, tekan **↻ Ambil daftar terbaru dari API** di Pengaturan AI untuk melihat model yang aktif di akun Anda, lalu **Tes koneksi**. Pilih model yang menerima **input gambar**. Bila endpoint menolak mode JSON (`response_format`), aplikasi otomatis mengulang tanpa mode itu.

## Alur kerja

1. **Pengaturan AI** (ikon ⚙): pilih penyedia, tempel API key, lalu tekan **Tes koneksi**. Opsional: isi harga model (USD per 1 juta token) supaya biaya tampil dalam $.
   - Gemini: https://aistudio.google.com/apikey (ada kuota gratis)
   - OpenAI: https://platform.openai.com/api-keys
   - Claude: https://console.anthropic.com/settings/keys
2. Tambah aset:
   - **Folder** (disarankan): ketik path folder atau klik **Pilih…**, lalu **Pindai folder**. Centang *Pakai metadata yang sudah ada di file* agar aset yang sudah bermetadata tidak diproses ulang.
   - **File:** seret file ke panel kiri. Untuk vektor, sertakan `nama.eps` **dan** `nama.jpg`.
   - **Teks:** satu deskripsi per baris.
3. Atur bahasa, jumlah keyword, keyword wajib, dan petunjuk default (misalnya lokasi). Simpan sebagai **preset** bila sering dipakai.
4. Tekan **Generate metadata**. Panel kiri menampilkan perkiraan token/biaya. Proses berjalan paralel. Saat kena limit per menit, antrean menunggu sesuai waktu dari penyedia lalu lanjut sendiri; aset tidak ditandai gagal. Bila kuota harian atau saldo habis, proses berhenti dan sisanya tetap di antrean.
5. Pilih **platform tujuan** di panel kanan. Skor kualitas per aset muncul di antrean. Filter **Perlu dicek** menampilkan aset yang belum disetujui dengan skor < 80, atau yang gambarnya tidak dilihat AI dengan jelas.
   - **Tinjau cepat** menampilkan aset itu satu per satu dengan gambar besar, yang paling berisiko dulu: `Enter` setujui, `R` minta AI mengulang (hasilnya kembali ke akhir daftar), `E` edit judul, `K` tambah keyword, `→` lewati, `←` kembali, `U` batalkan.
   - Persetujuan tersimpan. Aset muncul lagi bila dibuat ulang, atau bila ada error baru (mis. setelah ganti platform). Skor hanya memeriksa aturan platform, jadi cocokkan judul dengan gambarnya.
   - Untuk banyak aset sekaligus, pakai **Edit massal**.
6. Kirim ke portal:
   - **Unduh CSV** untuk platform yang dipilih, atau
   - **Tulis ke file** (Mode Folder, JPG/PNG): upload file langsung; Adobe Stock, Shutterstock, iStock, dan Dreamstime membaca judul & keyword dari file. EPS/AI/SVG/video tetap memakai CSV.

## Format CSV

| Format | Kolom | Catatan |
|---|---|---|
| Adobe Stock | `Filename,Title,Keywords,Category,Releases` | Category berupa ID angka 1–21. Tanpa BOM. |
| Shutterstock | `Filename,Description,Keywords,Categories,Editorial,Mature content,illustration` | Description = judul. Kategori dipetakan dari kategori Adobe; `illustration=yes` untuk vector/ilustrasi/3D. |
| Freepik | `Filename;Title;Keywords;Prompt;Model` | Pemisah titik koma. Prompt/Model untuk konten AI; prompt kosong diisi dari deskripsi. |
| Vecteezy | `Filename,Title,Description,Keywords,License` | License `pro`/`free`. |
| Dreamstime | `Filename,Image Name,Description,Category 1–3,keywords,Free,W-EL,P-EL,SR-EL,SR-Price,Editorial,MR doc Ids,Pr Docs` | Kategori Dreamstime diisi di portal. Lisensi default: Free=0, W-EL=1, P-EL=1, SR-EL=0. |
| 123RF | `oldfilename,123rf_filename,description,keywords,country` | description = judul. |
| Pond5 | `originalfilename,title,description,keywords,location,price` | Harga kosong = default akun. |
| iStock/Getty | — | Tanpa CSV: pakai **Tulis ke file**. |
| Semua kolom | Filename, Title, Description, Keywords, jumlah, kategori | Untuk Excel (dengan BOM, aman dari formula injection). |
| Kustom | Anda tentukan: `Header = {token}` per baris | Token: `{filename} {title} {description} {description_or_title} {keywords} {keywords_space} {keywords_semicolon} {keyword_count} {category_id} {category} {shutterstock_category} {kind} {releases} {prompt} {model}`. |

**Filename harus sama persis dengan file yang diupload.** Template platform bisa berubah, dan batas judul/keyword di app adalah nilai konservatif dari panduan portal (Des 2026). Cocokkan dengan contoh CSV terbaru di portal kontributor sebelum upload massal pertama; jika format berubah, pakai template kustom.

## Metadata di file (IPTC/XMP)

| Field | XMP | IPTC-IIM |
|---|---|---|
| Judul | `dc:title`, `photoshop:Headline` | 2:105 Headline (penuh), 2:05 Object Name (maks. 64 byte) |
| Deskripsi (atau judul jika kosong) | `dc:description` | 2:120 Caption |
| Keyword | `dc:subject` | 2:25 Keywords (UTF-8, 1:90) |

- JPG: segmen XMP (APP1) dan IPTC (APP13) diganti; EXIF, ICC, dan data gambar disalin byte-per-byte. PNG: chunk iTXt `XML:com.adobe.xmp`.
- XMP lama digabung, bukan dibuang: hanya 4 field di atas yang diganti (creator, rights, data Lightroom tetap ada). Dataset IPTC lain (mis. By-line, Copyright) juga dipertahankan.
- File ditulis atomik (temp + rename) setelah hasilnya dibaca ulang dan diverifikasi. Penulisan dibatalkan jika file berubah di disk saat diproses.

## Biaya & privasi

- Mode AI mengirim pratinjau JPEG (768 px *hemat* atau 1024 px *detail*, atur di Pengaturan) + prompt ke penyedia yang Anda pilih. Biaya ditagih oleh penyedia itu ke akun Anda.
- Token dihitung dari respons API (termasuk percobaan ulang), per aset dan total di bilah atas. Harga per model Anda isi sendiri karena harga penyedia sering berubah; estimasi biaya batch memakai rata-rata token aset yang sudah selesai.
- Model Gemini yang tersedia: `gemini-helium` (terbaru), `gemini-4-carbon`/`gemini-4-neon` (penalaran berat), `gemini-3.8-flash` (**default**), `gemini-3.6-flash`, `gemini-3.5-flash-lite` (paling murah). Tombol **↻ Ambil daftar terbaru dari API** di Pengaturan AI menampilkan semua model ≥ 3.5 yang aktif di akun Anda, termasuk rilis setelah aplikasi ini dibuat. Gemini 1.x/2.x sudah dihentikan Google; config lama yang memakainya otomatis dipindah ke default.
- Untuk batch ratusan file, pakai model murah: `gemini-3.5-flash-lite`, `gpt-6-luna`, `muse-ember-1.1`, atau `claude-haiku-5-5`. Default Claude adalah `claude-opus-5-6` (paling akurat, lebih mahal).
- API key disimpan di file config lokal (Windows: `%APPDATA%\StockMetadataStudio\`; macOS/Linux: folder kerja, izin 0600) dan tidak pernah dikirim balik ke browser. **Jangan bagikan file ini.**
- Alternatif lewat environment variable: `GEMINI_API_KEY`, `OPENAI_API_KEY`, `ANTHROPIC_API_KEY`, `META_API_KEY`, `OPENROUTER_API_KEY`, `XAI_API_KEY`, `MISTRAL_API_KEY`, `GROQ_API_KEY`, `SMS_CUSTOM_API_KEY`.
- Server hanya menerima koneksi dari `127.0.0.1`/`localhost` dan menolak request dari situs lain (proteksi DNS rebinding/CSRF).
- Mode Folder hanya membaca/menulis file yang ditemukan saat pemindaian (dirujuk lewat ID, bukan path dari browser). Hanya JPG/PNG yang pernah ditulis.

## Konfigurasi lanjutan (environment variable)

| Variabel | Fungsi |
|---|---|
| `PORT` | Port awal (default 3000 mode browser, 47821 aplikasi desktop; otomatis mencoba +1 s/d +9) |
| `NO_BROWSER=1` | Tidak membuka browser otomatis |
| `SMS_CONFIG` | Lokasi file pengaturan |
| `SMS_DATA_DIR` | Lokasi workspace & cache pratinjau (default: `%LOCALAPPDATA%\StockMetadataStudio`, atau `./sms-data` di macOS/Linux) |
| `SMS_OPENAI_BASE_URL` | Endpoint yang kompatibel dengan OpenAI (OpenRouter, LM Studio, Ollama: `http://localhost:11434/v1`) |
| `SMS_GEMINI_BASE_URL`, `SMS_ANTHROPIC_BASE_URL`, `SMS_META_BASE_URL`, `SMS_OPENROUTER_BASE_URL`, `SMS_XAI_BASE_URL`, `SMS_MISTRAL_BASE_URL`, `SMS_GROQ_BASE_URL`, `SMS_OLLAMA_BASE_URL`, `SMS_CUSTOM_BASE_URL` | Override endpoint per penyedia (proxy/testing) |
| `SMS_FFMPEG` | Lokasi `ffmpeg.exe` bila tidak ada di PATH/winget/scoop/chocolatey/`C:\ffmpeg\bin` |
| `SMS_GHOSTSCRIPT` | Lokasi `gswin64c.exe`/`gs` bila tidak ada di PATH atau `C:\Program Files\gs` |

## Pengembangan

```bash
cargo test --workspace           # unit test: cek pembaruan, batch, FFmpeg (HEVC), Ghostscript, thumbnail EPS/AI, registry penyedia, migrasi config, fallback, sanitizer, mesin lokal, parser AI, CSV, kualitas, IPTC/XMP, folder, cache
cargo build --release            # binary native
cargo build --release --target x86_64-pc-windows-gnu   # .exe Windows dari Linux (butuh mingw-w64)
scripts/build-windows.sh         # exe + installer NSIS + ZIP portable ke dist/ (butuh mingw-w64 & nsis)
node webapp/video/test.mjs       # test decoder video versi web
webapp/video/build.sh            # build ulang decoder video (butuh Emscripten 4.0.10; hanya bila decoder.c berubah)
scripts/build-web.sh             # versi web statis ke dist/web (butuh target wasm32 & wasm-bindgen-cli)
```

Struktur (`src/lib.rs` = crate inti `sms_core`, dipakai desktop dan web; sisanya khusus desktop):
```
src/lib.rs           Crate inti (tanpa I/O): ai, config, embed, export, imaging, local_engine, models, platforms, providers, quality, storage, thumbnail
src/imaging.rs       Decode, resize, JPEG, dHash pratinjau (sama persis di desktop & web)
src/main.rs          HTTP server (Axum), routing, host guard, settings/workspace/folder/embed API
src/desktop.rs       Jendela desktop Windows (tao + WebView2), single-instance
src/external.rs      Menjalankan alat eksternal opsional (timeout, tanpa jendela konsol)
src/ffmpeg.rs        Frame video lewat FFmpeg yang terpasang (opsional)
src/ghostscript.rs   Render EPS/AI lewat Ghostscript yang terpasang (opsional)
src/thumbnail.rs     Thumbnail tersemat di EPS/AI (XMP, header DOS EPS)
src/providers.rs     Registry penyedia AI (protokol, endpoint, env, model default)
src/ai.rs            Klien Gemini / Claude / OpenAI-compatible: prompt, retry+backoff, parsing JSON, token usage
src/local_engine.rs  Mesin offline berbasis kamus topik
src/models.rs        Kategori Adobe, opsi, sanitizer (limit, dedup, trademark)
src/platforms.rs     Batas & catatan per platform (satu tabel untuk CSV, QC, dan UI)
src/export.rs        Penulis CSV per platform + template kustom
src/quality.rs       Aturan kualitas per aset + deteksi duplikat (judul, keyword, dHash)
src/embed.rs         Baca/tulis IPTC-IIM + XMP di JPEG/PNG (merge, verifikasi, atomic)
src/library.rs       Pemindaian folder, registri uid→file, cache pratinjau/thumbnail, dHash
src/storage.rs       Folder data, atomic write, workspace.json
src/config.rs        Pengaturan per penyedia + rantai cadangan (atomic write, migrasi v0.4)
web/                 UI (index.html, app.js, style.css — vanilla JS, di-embed ke binary; juga dipakai versi web)
webapp/wasm/         Binding WebAssembly crate inti (wasm-bindgen)
webapp/web-backend.js  Versi web: menjawab /api/* di dalam browser (IndexedDB, File System Access, ZIP)
webapp/video/          Decoder frame video untuk web: decoder.c (di atas FFmpeg 7.1.1, LGPL 2.1+), worker.js, build.sh; hasil build di pkg/ ikut di-commit
webapp/make_index.py   index.html versi web dari web/index.html (CSP, path relatif)
assets/              Ikon & resource Windows (versi, ikon EXE)
installer/           Skrip installer NSIS
```

## Batasan

- AI bisa salah. Tinjau setiap judul dan keyword sebelum submit; akurasi metadata adalah tanggung jawab kontributor.
- EPS/AI tanpa JPG pratinjau: bila **Ghostscript** terpasang ([ghostscript.com](https://ghostscript.com/releases/gsdnld.html), gratis; tidak dibundel karena lisensi AGPL), file dirender penuh 1024 px. AI harus disimpan dengan opsi *Create PDF Compatible File* (default Illustrator). Tanpa Ghostscript, aplikasi memakai thumbnail yang tersemat di file (XMP dari Illustrator, atau pratinjau TIFF di header EPS). Resolusinya rendah (biasanya ±256 px), jadi JPG bernama sama tetap lebih akurat dan otomatis menggantikannya bila diseret belakangan. File tanpa thumbnail tersemat hanya dianalisis dari nama file/petunjuk. Metadata tidak ditulis ke EPS/AI/SVG/video (pakai CSV).
- Video dengan codec yang tidak didukung WebView2 (HEVC/H.265 dari kamera Sony/Canon/DJI/iPhone, ProRes, DNxHD): bila **FFmpeg** terpasang ([gyan.dev](https://www.gyan.dev/ffmpeg/builds/) atau `winget install ffmpeg`; tidak dibundel), aplikasi mengambil frame representatif (detik ke-1,5, filter *thumbnail*). Video yang diseret di-stream ke file sementara (maks. 16 GB, tidak dimuat ke RAM) lalu dihapus; di mode Folder file dibaca langsung dari disk. Tanpa FFmpeg, seret JPG bernama sama sebagai frame pratinjau.
- Format yang tidak bisa dibaca WebView2/browser (mis. TIFF) dikirim utuh ke server lokal untuk dibuat pratinjaunya (maks. 200 MB per file).
- Hasil v0.3 di aplikasi yang sama dipindahkan otomatis ke penyimpanan baru saat pertama dibuka (metadata saja; pratinjau lama memang tidak pernah disimpan).
- Aset dari drag & drop di aplikasi desktop tidak bisa diberi metadata ke file karena browser tidak memberi lokasi file aslinya; pakai Mode Folder. (Versi web mengunduh salinan bermetadata sebagai ZIP selama halaman belum dimuat ulang.)
- Deteksi gambar mirip memakai dHash pratinjau: andal untuk salinan/varian ukuran yang hampir identik, bukan untuk "komposisi mirip".
- Cek duplikat antar-aset dilewati jika lebih dari 5.000 aset bermetadata (kompleksitas O(n²)); aturan per aset tetap berjalan.
- Bukan alat resmi Adobe/Freepik/Vecteezy dan tidak menjamin aset diterima.
