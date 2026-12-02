#!/usr/bin/env bash
# Builds the macOS (universal .dmg) and Windows (NSIS .exe installer, cross-compiled with
# cargo-xwin) deliverables from macOS, then copies them to ./release/.
# Usage: scripts/package.sh [mac|win|all]   (default: all)
set -euo pipefail
cd "$(dirname "$0")/.."

export PATH="/opt/homebrew/opt/rustup/bin:$HOME/.cargo/bin:/opt/homebrew/opt/llvm/bin:$PATH"
TARGET="${1:-all}"
mkdir -p release

if [[ "$TARGET" == "mac" || "$TARGET" == "all" ]]; then
  echo "▶ Building universal macOS app (.app)"
  npm run tauri build -- --target universal-apple-darwin --bundles app
  APP="src-tauri/target/universal-apple-darwin/release/bundle/macos/Mbox Viewer.app"
  VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
  DMG="release/Mbox Viewer_${VERSION}_universal.dmg"
  # Tauri's DMG bundler drives the Finder through AppleScript (fails outside an interactive
  # session): the image is built with hdiutil instead, undecorated, with an /Applications link.
  echo "▶ Creating DMG: $DMG"
  STAGE="$(mktemp -d)"
  cp -R "$APP" "$STAGE/"
  ln -s /Applications "$STAGE/Applications"
  rm -f "$DMG"
  hdiutil create -volname "Mbox Viewer" -srcfolder "$STAGE" -ov -format UDZO -fs HFS+ "$DMG" >/dev/null
  hdiutil verify "$DMG" >/dev/null
  rm -rf "$STAGE"
fi

if [[ "$TARGET" == "win" || "$TARGET" == "all" ]]; then
  echo "▶ Building Windows x64 (NSIS installer) with cargo-xwin"
  command -v cargo-xwin >/dev/null || { echo "cargo-xwin not found: cargo install cargo-xwin"; exit 1; }
  command -v makensis >/dev/null || { echo "NSIS not found: brew install nsis"; exit 1; }
  npm run tauri build -- --runner cargo-xwin --target x86_64-pc-windows-msvc --bundles nsis
  VERSION="$(node -p "require('./src-tauri/tauri.conf.json').version")"
  cp -f "src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/Mbox Viewer_${VERSION}_x64-setup.exe" release/
fi

(cd release && shasum -a 256 *.dmg *.exe > SHA256SUMS.txt 2>/dev/null || true)
echo "✔ Deliverables:"
ls -la release/
