#!/usr/bin/env bash
# Rebuild pkg/decoder.{js,wasm}: FFmpeg (LGPL 2.1+, no GPL/nonfree parts, unmodified) with only the
# demuxers and decoders the web version needs. The result is committed, so the normal web build
# does not need Emscripten; run this only after changing decoder.c or the lists below.
# Needs Emscripten 4.0.10 on PATH (source emsdk_env.sh). Work files go to target/video.
set -euo pipefail
cd "$(dirname "$0")"

VER=7.1.1
SHA=f117507dc501f2a6c11f9241d8d0c3213846cfad91764361af37befd6b6c523d
DECODERS=hevc,h264,prores,dnxhd,cfhd,qtrle,png,mjpeg,mpeg4,mpeg2video,hap,rawvideo,v210
WORK=../../target/video
command -v emcc >/dev/null || { echo "emcc tidak ditemukan: aktifkan Emscripten 4.0.10 dulu" >&2; exit 1; }

mkdir -p "$WORK" pkg
WORK=$(cd "$WORK" && pwd)
SRC=$WORK/FFmpeg-n$VER
if [ ! -d "$SRC" ]; then
  curl -sSfL -o "$WORK/ffmpeg.tgz" "https://codeload.github.com/FFmpeg/FFmpeg/tar.gz/refs/tags/n$VER"
  echo "$SHA  $WORK/ffmpeg.tgz" | sha256sum -c -
  tar -xzf "$WORK/ffmpeg.tgz" -C "$WORK"
fi

FLAGS="-O3 -msimd128 -sUSE_ZLIB=1"
mkdir -p "$WORK/build"
(
  cd "$WORK/build"
  "$SRC/configure" --cc=emcc --cxx=em++ --ar=emar --ranlib=emranlib --nm=emnm --objcc=emcc \
    --target-os=none --arch=x86_32 --enable-cross-compile --disable-asm --disable-stripping \
    --disable-everything --disable-autodetect --disable-programs --disable-doc --disable-network \
    --disable-pthreads --disable-avdevice --disable-avfilter --disable-swresample --disable-postproc \
    --disable-debug --enable-zlib --enable-demuxer=mov,matroska --enable-decoder="$DECODERS" \
    --enable-parser=hevc,h264,mpeg4video,mpegvideo,mjpeg,png \
    --extra-cflags="$FLAGS" --extra-ldflags="$FLAGS" > configure.log || { tail -20 ffbuild/config.log; exit 1; }
  grep -q '^#define CONFIG_GPL 0' config.h
  make -j"$(nproc)" > make.log 2>&1 || { tail -30 make.log; exit 1; }
)

B=$WORK/build
emcc $FLAGS decoder.c -I"$SRC" -I"$B" "$B/libavformat/libavformat.a" "$B/libavcodec/libavcodec.a" \
  "$B/libswscale/libswscale.a" "$B/libavutil/libavutil.a" -o pkg/decoder.js \
  -sMODULARIZE -sEXPORT_ES6 -sENVIRONMENT=worker,node -sFILESYSTEM=0 -sDYNAMIC_EXECUTION=0 \
  -sALLOW_MEMORY_GROWTH -sMAXIMUM_MEMORY=2GB -sSTACK_SIZE=2MB -sWASM_BIGINT \
  -sINCOMING_MODULE_JS_API=[] -sEXPORTED_RUNTIME_METHODS=UTF8ToString,HEAPU8
cp "$SRC/COPYING.LGPLv2.1" pkg/COPYING.LGPLv2.1
ls -l pkg
