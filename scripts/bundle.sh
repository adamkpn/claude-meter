#!/usr/bin/env bash
# Builds target/claude-meter.app: a menu-bar-only bundle (LSUIElement, no Dock icon)
# suitable for /Applications and Login Items.
set -euo pipefail
cd "$(dirname "$0")/.."

# Pin the target dir so a CARGO_TARGET_DIR / build.target-dir override can't move the binary.
cargo build --release --target-dir target

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
app=target/claude-meter.app

rm -rf "$app"
mkdir -p "$app/Contents/MacOS"
cp target/release/claude-meter "$app/Contents/MacOS/claude-meter"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>claude-meter</string>
  <key>CFBundleIdentifier</key><string>local.claude-meter</string>
  <key>CFBundleExecutable</key><string>claude-meter</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>12.0</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST

# Ad-hoc signature so Gatekeeper accepts the locally built bundle.
codesign --force --sign - "$app" >/dev/null

echo "Built $app"
