#!/usr/bin/env bash
# Build script: the GNU linker cannot handle non-ASCII target paths, so build into an ASCII temp dir.
set -e
cd "$(dirname "$0")"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-/c/Users/USR/AppData/Local/Temp/ttbot_target}"
export RUSTFLAGS="-C target-feature=+crt-static"
cargo build --release "$@"
mkdir -p dist
cp "$CARGO_TARGET_DIR/release/tankbot.exe" dist/tankbot.exe
echo "built bot/dist/tankbot.exe"
