#!/bin/sh
set -eu
cd "$(dirname "$0")/.."
cargo build --locked --release --target wasm32-unknown-unknown -p fig2slint-plugin
mkdir -p dist/fig2slint-plugin
cp crates/plugin/package/figcraft-plugin.json dist/fig2slint-plugin/
cp "${CARGO_TARGET_DIR:-target}/wasm32-unknown-unknown/release/fig2slint_plugin.wasm" dist/fig2slint-plugin/
printf '%s\n' "dist/fig2slint-plugin/figcraft-plugin.json"
if [ -d crates/plugin/package/assets ]; then
    cp -R crates/plugin/package/assets dist/fig2slint-plugin/
fi
