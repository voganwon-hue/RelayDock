#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PROFILE="${1:-debug}"
TARGET="${2:-}"

if [ -n "$TARGET" ]; then
  OUT_DIR="$ROOT/target/$TARGET/$PROFILE"
else
  OUT_DIR="$ROOT/target/$PROFILE"
fi

BIN="$OUT_DIR/relaydock"
APP="$OUT_DIR/RelayDock.app"

if [ ! -x "$BIN" ]; then
  echo "Binary not found: $BIN (run cargo build first)" >&2
  exit 1
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/RelayDock"
cp "$ROOT/packaging/macos/Info.plist" "$APP/Contents/Info.plist"
cp "$ROOT/packaging/macos/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"

if [ -n "${APP_VERSION:-}" ]; then
  /usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString $APP_VERSION" "$APP/Contents/Info.plist"
  /usr/libexec/PlistBuddy -c "Set :CFBundleVersion $APP_VERSION" "$APP/Contents/Info.plist"
fi

if command -v codesign >/dev/null 2>&1; then
  codesign --force --deep --sign - "$APP"
fi

echo "Bundled: $APP"
