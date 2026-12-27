{
  description = "Dreamwork compression worklet (DEFLATE, LZ4, LZMA, LZW) for Garry's Mod's Chromium 86 WebAssembly";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    # Patched wamrc for compress.aot; AOT code depends on gm_wasm's exact WAMR version.
    # Not following our nixpkgs, so the .aot is built exactly as gm_wasm builds it.
    gm_wasm.url = "github:unknown-gd/gm_wasm";
  };

  outputs = { nixpkgs, rust-overlay, gm_wasm, ... }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f system (import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      }));
    in {
      devShells = forAll (system: pkgs:
        let wamrc = gm_wasm.packages.${system}.wamrc or null;
        in {
        default = pkgs.mkShell ({
          packages = [
            # Keep in sync with rust-toolchain.toml. -Z build-std needs nightly + rust-src.
            (pkgs.rust-bin.nightly."2025-07-01".minimal.override {
              extensions = [ "rust-src" "rustfmt" "clippy" ];
              targets = [ "wasm32-unknown-unknown" ];
            })
            pkgs.wasm-tools
            pkgs.nodejs
          ] ++ nixpkgs.lib.optional (wamrc != null) wamrc;
        } // nixpkgs.lib.optionalAttrs (wamrc != null) {
          # scripts/build.sh also writes dist/compress.aot when WAMRC is set.
          WAMRC = "${wamrc}/bin/wamrc";
        });
      });
    };
}
