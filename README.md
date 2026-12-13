# Stock Metadata Studio

Aplikasi web lokal untuk membantu menyusun draft metadata microstock. Backend ditulis dengan Rust + Axum; antarmukanya HTML/CSS/JavaScript tanpa framework frontend.

## Fitur

- Generator judul, deskripsi, rekomendasi kategori, dan keyword berdasarkan deskripsi aset yang dimasukkan.
- Proses batch hingga 100 subjek (satu subjek per baris).
- Pengaturan bahasa metadata, jenis aset, gaya visual, latar, orientasi, dan keyword tambahan.
- Edit hasil sebelum disalin atau diekspor.
- Salin title, deskripsi, keyword, atau seluruh metadata.
- Ekspor CSV yang bisa dibuka di Excel/LibreOffice.
- Tidak membutuhkan API key dan tidak mengirim input ke layanan AI eksternal.

## Persyaratan

- Rust stable dan Cargo. Instalasi: https://rust-lang.org/tools/install/
- Koneksi internet hanya diperlukan saat pertama kali Cargo mengunduh dependency, kecuali dependency telah tersedia di cache lokal.

## Menjalankan di Windows

1. Ekstrak ZIP ini.
2. Instal Rust dari halaman resmi di atas jika belum terpasang.
3. Buka folder `stock_metadata_studio` di Terminal / PowerShell.
4. Jalankan:

   ```powershell
   cargo run
   ```

5. Buka http://127.0.0.1:3000 pada browser.
6. Untuk menghentikan server, tekan `Ctrl+C` pada terminal.

Alternatif, klik dua kali `run-windows.bat`.

## Menjalankan di macOS / Linux

Dari folder proyek:

```bash
chmod +x run-unix.sh
./run-unix.sh
```

atau gunakan `cargo run`.

## Cara menggunakan

1. Pilih bahasa metadata. Untuk hasil konsisten, masukkan subjek dalam bahasa yang sama.
2. Deskripsikan konten yang benar-benar tampak. Satu subjek per baris untuk batch.
3. Pilih jenis aset dan atribut hanya jika benar-benar sesuai (contohnya jangan memilih latar transparan bila aset tidak transparan).
4. Tekan **Generate metadata**.
5. Edit judul, deskripsi, keyword, atau kategori di panel hasil.
6. Salin metadata atau unduh CSV.

## Catatan penting

Ini **bukan model AI atau sistem pengenalan gambar**. Generator menggunakan aturan, token dari teks, dan kamus lokal kecil untuk menyarankan keyword. Ia tidak melihat atau menganalisis piksel gambar. Deskripsi yang dimasukkan harus akurat, dan setiap keyword perlu diperiksa agar tidak menyesatkan atau tidak relevan. Sistem ini tidak menjamin aset diterima oleh platform microstock.

Batas 70 karakter untuk judul dan 49 keyword mengikuti panduan Adobe Stock yang dirujuk saat proyek dibuat; periksa pedoman terbaru platform tujuan sebelum upload.

## Sumber referensi

- Adobe Stock — judul dan keyword efektif: https://helpx.adobe.com/stock/contributor/content-policies-guidelines/metadata/tips-effective-titles-keywords.html
- Adobe Stock — pedoman pengiriman konten: https://helpx.adobe.com/stock/contributor/get-started/manage-your-account/account-submission-guidelines.html
- Axum documentation: https://docs.rs/axum/latest/axum/
- Cargo `run`: https://doc.rust-lang.org/cargo/commands/cargo-run.html
