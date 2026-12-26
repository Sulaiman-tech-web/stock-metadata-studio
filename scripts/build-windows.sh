#!/usr/bin/env bash
# Build the Windows desktop app on Linux: .exe + installer (setup.exe) + portable .zip.
# Needs: rustup target x86_64-pc-windows-gnu, mingw-w64 (gcc + windres), nsis (makensis), zip, python3.
#   sudo apt-get install -y gcc-mingw-w64-x86-64 nsis zip
#   rustup target add x86_64-pc-windows-gnu
set -euo pipefail
cd "$(dirname "$0")/.."

TARGET=x86_64-pc-windows-gnu
VERSION=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
APP=dist/app
OUT=dist

# Code signing (optional): SMS_SIGN is the absolute path of a program that signs the file given as its
# only argument in place, whatever the certificate provider. The app, the uninstaller and the
# installer are signed; WebView2Loader.dll already carries Microsoft's signature.
SIGN=${SMS_SIGN:-}
sign() { [ -z "$SIGN" ] || "$SIGN" "$1"; }
NSIS_SIGN=()
[ -z "$SIGN" ] || NSIS_SIGN=(-DSIGN="$SIGN")

cargo build --release --target "$TARGET"

# Microsoft's redistributable WebView2 loader ships inside the webview2-com-sys crate.
WV2_DIR=$(cargo metadata --format-version 1 --filter-platform "$TARGET" | python3 -c '
import json, sys, os
pkgs = json.load(sys.stdin)["packages"]
print(next(os.path.dirname(p["manifest_path"]) for p in pkgs if p["name"] == "webview2-com-sys"))')
LOADER="$WV2_DIR/x64/WebView2Loader.dll"
[ -f "$LOADER" ] || { echo "WebView2Loader.dll tidak ditemukan di $WV2_DIR" >&2; exit 1; }

rm -rf "$APP" && mkdir -p "$APP"
cp "target/$TARGET/release/stock_metadata_studio.exe" "$APP/StockMetadataStudio.exe"
sign "$APP/StockMetadataStudio.exe"
cp "$LOADER" "$APP/WebView2Loader.dll"
cat > "$APP/README.txt" <<EOF
Stock Metadata Studio $VERSION (Windows)

Jalankan StockMetadataStudio.exe. Aplikasi terbuka di jendelanya sendiri.
WebView2Loader.dll harus berada di folder yang sama dengan .exe.

Pengaturan & API key : %APPDATA%\\StockMetadataStudio\\
Workspace, pratinjau & cache: %LOCALAPPDATA%\\StockMetadataStudio\\
Mode browser (opsional): StockMetadataStudio.exe --browser

Butuh "Microsoft Edge WebView2 Runtime" (sudah ada di Windows 11 dan Windows 10 terbaru).
Jika belum ada, aplikasi otomatis dibuka di browser.

Source: https://github.com/Sulaiman-tech-web/stock-metadata-studio
EOF
sed -i 's/$/\r/' "$APP/README.txt"

# Installer
makensis -V2 "${NSIS_SIGN[@]}" -DVERSION="$VERSION" -DSRC="../$APP" -DOUTFILE="../$OUT/StockMetadataStudio-Setup-$VERSION.exe" installer/installer.nsi
sign "$OUT/StockMetadataStudio-Setup-$VERSION.exe"

# Portable zip
rm -f "$OUT/StockMetadataStudio-Portable-$VERSION.zip"
(cd "$APP" && zip -q -r "../StockMetadataStudio-Portable-$VERSION.zip" .)

echo
echo "Selesai:"
ls -la "$OUT"/StockMetadataStudio-*"$VERSION"*
