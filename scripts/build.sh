#!/usr/bin/env sh
set -eu

cd "$(dirname "$0")/.."
mkdir -p dist

cargo build --locked --target-dir target --release --target wasm32-unknown-unknown

cp target/wasm32-unknown-unknown/release/compress.wasm dist/

# gm_wasm's patched wamrc ( `nix build ~/Projects/gm_wasm#wamrc` ) also builds compress.aot ( x86_64 ) for the server,
# stock wamrc output ignores gm_wasm deadlines and `close`
if [ -n "${WAMRC:-}" ]; then
    "$WAMRC" --target=x86_64 --opt-level=3 --bounds-checks=1 --stack-bounds-checks=1 --enable-multi-thread \
        -o dist/compress.aot dist/compress.wasm
fi
