#!/usr/bin/env bash
# Linux / macOS twin of tools/build_wasm.cmd: rebuilds web/pkg/* and sdk/sim.wasm.
# Same flags as the Windows script, plus the CARGO_HOME path remap so no local path
# ends up in the wasm. Needs Rust 1.97.0 and wasm-bindgen-cli matching Cargo.lock.
set -euo pipefail
cd "$(dirname "$0")/.."

want=$(awk '/^\[\[package\]\]/{p=0} /^name = "wasm-bindgen"$/{p=1} p&&/^version = /{gsub(/"/,"",$3); print $3; exit}' Cargo.lock)
have=$(wasm-bindgen --version 2>/dev/null | awk '{print $2}')
if [ -z "$want" ] || [ "$want" != "$have" ]; then
  echo "[ERROR] Cargo.lock wants wasm-bindgen ${want:-?}, found ${have:-none}." >&2
  echo "Install it with: cargo install wasm-bindgen-cli --version ${want:-<version>} --locked" >&2
  exit 1
fi

target_dir=${CARGO_TARGET_DIR:-target}
env -u RUSTFLAGS CARGO_TARGET_DIR="$target_dir" \
  CARGO_ENCODED_RUSTFLAGS="--remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo" \
  cargo build -p tank_web -p tank_sim_wasm --target wasm32-unknown-unknown --release --locked

release="$target_dir/wasm32-unknown-unknown/release"
mkdir -p web/pkg
# The debug name section is a third of a megabyte nobody downloads for.
wasm-bindgen --target web --no-typescript --remove-name-section --out-dir web/pkg "$release/tank_web.wasm"
cp "$release/tank_sim_wasm.wasm" sdk/sim.wasm
rm -f web/pkg/.gitignore web/pkg/tank_web.d.ts web/pkg/tank_web_bg.wasm.d.ts
sha256sum web/pkg/tank_web.js web/pkg/tank_web_bg.wasm sdk/sim.wasm 2>/dev/null || shasum -a 256 web/pkg/tank_web.js web/pkg/tank_web_bg.wasm sdk/sim.wasm
