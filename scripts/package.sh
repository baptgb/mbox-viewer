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
  echo "▶ Build macOS universel (.app)"
  npm run tauri build -- --target universal-apple-darwin --bundles app
  APP="src-tauri/target/universal-apple-darwin/release/bundle/macos/Mbox Viewer.app"
  VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
  DMG="release/Mbox Viewer_${VERSION}_universal.dmg"
  # Le bundler DMG de Tauri pilote le Finder par AppleScript (échoue hors session interactive) :
  # on construit l'image avec hdiutil, sans décoration, avec un raccourci vers /Applications.
  echo "▶ Création du DMG : $DMG"
  STAGE="$(mktemp -d)"
  cp -R "$APP" "$STAGE/"
  ln -s /Applications "$STAGE/Applications"
  rm -f "$DMG"
  hdiutil create -volname "Mbox Viewer" -srcfolder "$STAGE" -ov -format UDZO -fs HFS+ "$DMG" >/dev/null
  hdiutil verify "$DMG" >/dev/null
  rm -rf "$STAGE"
fi

if [[ "$TARGET" == "win" || "$TARGET" == "all" ]]; then
  echo "▶ Build Windows x64 (installeur NSIS) via cargo-xwin"
  command -v cargo-xwin >/dev/null || { echo "cargo-xwin manquant : cargo install cargo-xwin"; exit 1; }
  command -v makensis >/dev/null || { echo "NSIS manquant : brew install nsis"; exit 1; }
  npm run tauri build -- --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis
  VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
  cp -f "src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/Mbox Viewer_${VERSION}_x64-setup.exe" release/
fi

(cd release && shasum -a 256 *.dmg *.exe > SHA256SUMS.txt 2>/dev/null || true)
echo "✔ Livrables :"
ls -la release/
