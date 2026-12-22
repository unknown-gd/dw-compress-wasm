{
  description = "Dreamwork compression worklet (DEFLATE, LZ4, LZMA, LZW) for Garry's Mod's Chromium 86 WebAssembly";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { nixpkgs, rust-overlay, ... }:
    let
      systems = [ "x86_64-linux" "aarch64-linux" "aarch64-darwin" ];
      forAll = f: nixpkgs.lib.genAttrs systems (system: f (import nixpkgs {
        inherit system;
        overlays = [ rust-overlay.overlays.default ];
      }));
    in {
      devShells = forAll (pkgs: {
        default = pkgs.mkShell {
          packages = [
            # Keep in sync with rust-toolchain.toml. -Z build-std needs nightly + rust-src.
            (pkgs.rust-bin.nightly."2025-07-01".minimal.override {
              extensions = [ "rust-src" "rustfmt" "clippy" ];
              targets = [ "wasm32-unknown-unknown" ];
            })
            pkgs.wasm-tools
            pkgs.nodejs
          ];
        };
      });
    };
}
