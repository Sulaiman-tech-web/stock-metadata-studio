@echo off
cd /d "%~dp0"
if exist "StockMetadataStudio.exe" (
  start "" "StockMetadataStudio.exe"
) else (
  echo Menjalankan dari source code (butuh Rust)...
  cargo run --release
  pause
)
