#!/usr/bin/env sh
set -eu

cd "$(dirname "$0")/.."
mkdir -p dist

cargo build --locked --target-dir target --release --target wasm32-unknown-unknown

cp target/wasm32-unknown-unknown/release/compress.wasm dist/
