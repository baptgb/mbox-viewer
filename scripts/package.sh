#!/usr/bin/env bash
# Construit les livrables macOS (.dmg universel) et Windows (installeur NSIS .exe, compilation
# croisée via cargo-xwin) depuis macOS, puis les copie dans ./release/.
# Usage : scripts/package.sh [mac|win|all]   (défaut : all)
set -euo pipefail
cd "$(dirname "$0")/.."

export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:/opt/homebrew/opt/llvm/bin:$PATH"
TARGET="${1:-all}"
mkdir -p release

if [[ "$TARGET" == "mac" || "$TARGET" == "all" ]]; then
  echo "▶ Build macOS universel (.app + .dmg)"
  npm run tauri build -- --target universal-apple-darwin --bundles app,dmg
  cp -f src-tauri/target/universal-apple-darwin/release/bundle/dmg/*.dmg release/
fi

if [[ "$TARGET" == "win" || "$TARGET" == "all" ]]; then
  echo "▶ Build Windows x64 (installeur NSIS) via cargo-xwin"
  command -v cargo-xwin >/dev/null || { echo "cargo-xwin manquant : cargo install cargo-xwin"; exit 1; }
  command -v makensis >/dev/null || { echo "NSIS manquant : brew install nsis"; exit 1; }
  npm run tauri build -- --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis
  cp -f src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/*.exe release/
fi

echo "✔ Livrables :"
ls -la release/
