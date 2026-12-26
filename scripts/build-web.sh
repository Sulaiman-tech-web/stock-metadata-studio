#!/usr/bin/env bash
# Build the web version: a static site (HTML + JS + WebAssembly) in dist/web/, ready for any
# static host (GitHub Pages, Cloudflare Pages, Netlify, an S3 bucket...). No server code.
# Needs: rustup target wasm32-unknown-unknown and wasm-bindgen-cli matching webapp/wasm/Cargo.toml:
#   rustup target add wasm32-unknown-unknown
#   cargo install wasm-bindgen-cli --version 0.2.100 --locked
# Optional: wasm-opt (binaryen) shrinks the .wasm by ~30%.
set -euo pipefail
cd "$(dirname "$0")/.."

OUT=dist/web
WASM=target/wasm32-unknown-unknown/release/sms_web.wasm
WANT=$(grep -m1 '^wasm-bindgen = ' webapp/wasm/Cargo.toml | sed -E 's/.*"=?([0-9.]+)".*/\1/')
HAVE=$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')
[ "$WANT" = "$HAVE" ] || { echo "wasm-bindgen-cli $WANT dibutuhkan (terpasang: ${HAVE:-tidak ada}): cargo install wasm-bindgen-cli --version $WANT --locked" >&2; exit 1; }

# Size matters more than raw speed for a download: opt-level s.
CARGO_PROFILE_RELEASE_OPT_LEVEL=s cargo build -p sms_web --target wasm32-unknown-unknown --release

rm -rf "$OUT" && mkdir -p "$OUT/pkg"
wasm-bindgen --target web --no-typescript --out-dir "$OUT/pkg" "$WASM"
if command -v wasm-opt >/dev/null; then
  wasm-opt -Os --enable-bulk-memory --enable-nontrapping-float-to-int -o "$OUT/pkg/sms_web_bg.wasm" "$OUT/pkg/sms_web_bg.wasm"
fi

cp web/app.js web/sales.js web/timer.js web/style.css webapp/web-backend.js webapp/_headers "$OUT/"
mkdir -p "$OUT/video"
cp -r webapp/video/worker.js webapp/video/pkg "$OUT/video/" # prebuilt, see webapp/video/build.sh
cp assets/icon.png "$OUT/icon.png"
cp assets/icon.ico "$OUT/favicon.ico"
python3 webapp/make_index.py web/index.html "$OUT/index.html"
touch "$OUT/.nojekyll" # GitHub Pages: serve files as they are

echo "Selesai: $OUT ($(du -sh "$OUT" | cut -f1)). Coba lokal: python3 -m http.server -d $OUT 8080"
