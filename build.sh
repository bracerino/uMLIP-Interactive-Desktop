#!/usr/bin/env bash
# Build the server and the browser part. Needs Rust (https://rustup.rs).
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")"
export PATH="$PWD/tools/bin:$HOME/.cargo/bin:$PATH"
WB=0.2.108
rustup target list --installed | grep -q wasm32-unknown-unknown || rustup target add wasm32-unknown-unknown
[[ "$(wasm-bindgen --version 2>/dev/null)" == *"$WB" ]] || cargo install wasm-bindgen-cli --version $WB --root tools
cargo build --release -p umlip-rust
cargo build --profile wasm -p umlip-web --target wasm32-unknown-unknown
rm -rf dist.new && mkdir -p dist.new/pkg
wasm-bindgen --target web --no-typescript --out-dir dist.new/pkg target/wasm32-unknown-unknown/wasm/umlip_web.wasm
cp -r web/static/* dist.new/
rm -rf dist && mv dist.new dist
echo "Built. Start with ./run.sh"
