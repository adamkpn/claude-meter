#!/usr/bin/env bash
# Builds "Claude Meter.app": a menu-bar-only bundle (LSUIElement, no Dock icon)
# suitable for /Applications and Login Items.
#
#   scripts/bundle.sh             build for this Mac, write "target/Claude Meter.app"
#   scripts/bundle.sh BIN APP     wrap an existing binary (make dist: universal) as APP
set -euo pipefail
cd "$(dirname "$0")/.."

if [ $# -eq 0 ]; then
  # Pin the target dir so a CARGO_TARGET_DIR / build.target-dir override can't move the binary.
  cargo build --release --target-dir target
  bin=target/release/claude-meter
  app="target/Claude Meter.app"
elif [ $# -eq 2 ]; then
  bin=$1
  app=$2
  [ -f "$bin" ] || { echo "bundle.sh: no binary at $bin" >&2; exit 1; }
else
  echo "usage: scripts/bundle.sh [BIN APP]" >&2
  exit 2
fi

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)

rm -rf "$app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/claude-meter"
# Drawn by packaging/make-icon.swift (`make icon`); committed so builds don't need Swift.
cp packaging/AppIcon.icns "$app/Contents/Resources/AppIcon.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Claude Meter</string>
  <key>CFBundleDisplayName</key><string>Claude Meter</string>
  <key>CFBundleIdentifier</key><string>io.github.adamkpn.claude-meter</string>
  <key>CFBundleExecutable</key><string>claude-meter</string>
  <key>CFBundleIconFile</key><string>AppIcon</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST

# Ad-hoc signature: Apple Silicon refuses to run unsigned code. It is not
# notarized, so a downloaded copy still needs "Open Anyway" once.
codesign --force --sign - "$app" >/dev/null

echo "Built $app"
