# Dreamwork compression worklet

Run `scripts/build.sh` with rustup on the path, or `nix develop` for a pinned toolchain. The pinned nightly rebuilds the standard library with the WebAssembly features supported by Garry’s Mod’s Chromium 86. The result is `dist/compress.wasm`.

When `WAMRC` points at gm_wasm's patched `wamrc`, the script also writes `dist/compress.aot` for x86_64 Linux servers. The dev shell sets it. Stock `wamrc` output ignores gm_wasm deadlines and `close`, so use only gm_wasm's build (`nix build github:unknown-gd/gm_wasm#wamrc`). AOT code depends on the runtime's exact WAMR version, so run `nix flake update gm_wasm` whenever gm_wasm updates WAMR. Copy it to `garrysmod/data/dreamwork/worklets/compress.aot` on the server, Dreamwork never downloads it: `.aot` files are native code, so load only ones you built or got from a release you trust.

For a local installation, copy the binary to `garrysmod/data/dreamwork/worklets/compress.dat` on each machine that runs the worklet. Run `worklets drop compress` after replacing the binary. Dreamwork loads the module on the first async codec call, and uses the realm’s existing codecs when the module cannot start.

The module implements raw DEFLATE, raw LZ4, LZMA with a known-size header, and Dreamwork’s configurable LZW bitstream. Dreamwork owns zlib and gzip framing, checksums, and HolyLib’s LZ4 prefix. zlib-rs handles DEFLATE strategies and dictionaries. oxiarc-lz4 supports LZ4 encoder acceleration, and lz4_flex checks raw block termination on decode. lzma-rust2 supplies the LZMA reader and writer. The LZW implementation supports Dreamwork’s implicit dictionary resets, custom alphabets, padding, and code widths up to 16 bits.

Each pool lease owns one job. Write the input and optional dictionary or format bytes at the pointer returned by `prepare`, invoke `process` on the worker, then read `output_len` bytes at `output_ptr`. A nonzero status returns an error message in the same buffer. For inflate jobs, `consumed` gives the compressed byte count through the end of the stream.

Decoders cap their output at 256 MiB by default. Call `set_limit(bytes)` before `process` to change it. The cap applies to DEFLATE, LZ4, LZMA and LZW decoding and also bounds the LZMA dictionary memory. LZ4 decoding additionally takes its own cap in `level`. Exceeding a cap returns status -1 with a message.

LZW streams without an end code cannot be told apart from their trailing padding bits when the code width is no wider than a symbol. Enable the end code (flag `2`) for narrow literal widths or alphabets.

## Tests

`nix develop --command npm test` builds the module and runs `test/compress.test.mjs`: round trips for every operation, interoperability with Node’s zlib, error paths, and a `wasm-tools validate` gate limited to the Chromium 86 feature set (skipped when `wasm-tools` is missing). CI runs the same command and publishes `compress.wasm` and `compress.aot` (x86_64) with `SHA256SUMS`.
