#!/usr/bin/env bash
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
PROFILE="${1:-debug}"
BIN="$ROOT/target/$PROFILE/relaydock"
APP="$ROOT/target/$PROFILE/RelayDock.app"

if [ ! -x "$BIN" ]; then
  echo "Binary not found: $BIN (run cargo build first)" >&2
  exit 1
fi

rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$BIN" "$APP/Contents/MacOS/RelayDock"
cp "$ROOT/packaging/macos/Info.plist" "$APP/Contents/Info.plist"
cp "$ROOT/packaging/macos/AppIcon.icns" "$APP/Contents/Resources/AppIcon.icns"
echo "Bundled: $APP"
