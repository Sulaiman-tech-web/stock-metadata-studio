#!/usr/bin/env bash
# Build dist/web on Cloudflare Workers Builds (run by `wrangler deploy`, see wrangler.jsonc).
# Installs what the build image lacks, then runs the normal web build.
set -euo pipefail
cd "$(dirname "$0")/.."

# Local machine / already prepared: only the build itself.
export PATH="$HOME/.cargo/bin:$PATH"
if ! command -v rustup >/dev/null; then
  curl --proto '=https' --tlsv1.2 -sSfL https://sh.rustup.rs | sh -s -- -y --profile minimal --default-toolchain stable
fi
rustup target add wasm32-unknown-unknown

# Prebuilt CLI (compiling it takes minutes). Keep in step with webapp/wasm/Cargo.toml.
VER=0.2.100
SHA=63d6a38deb65bd7023c02bdf382ab66b0d2c0241c8582fd3413b5a808b8aeb5b
if [ "$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')" != "$VER" ]; then
  if [ "$(uname -sm)" = "Linux x86_64" ]; then
    NAME=wasm-bindgen-$VER-x86_64-unknown-linux-musl
    TMP=$(mktemp -d)
    trap 'rm -rf "$TMP"' EXIT
    curl --proto '=https' -sSfL -o "$TMP/wb.tgz" "https://github.com/wasm-bindgen/wasm-bindgen/releases/download/$VER/$NAME.tar.gz"
    echo "$SHA  $TMP/wb.tgz" | sha256sum -c -
    tar -xzf "$TMP/wb.tgz" -C "$TMP"
    export PATH="$TMP/$NAME:$PATH"
  else
    cargo install wasm-bindgen-cli --version "$VER" --locked
  fi
fi

bash scripts/build-web.sh
