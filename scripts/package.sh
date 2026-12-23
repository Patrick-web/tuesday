#!/usr/bin/env bash
# Build Tuesday.app (and a zip of it) in dist/.
# Fonts are compiled into the binary, so the bundle is the executable, Info.plist and
# the icon (made from assets/icon/Tuesday.svg by scripts/icon.sh).
# Signed ad hoc: fine on this Mac; other Macs need right-click → Open the first time.
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
app=dist/Tuesday.app

cargo build --release -p tuesday-app

rm -rf "$app" dist/Tuesday.zip
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp target/release/tuesday "$app/Contents/MacOS/Tuesday"
cp assets/icon/Tuesday.icns "$app/Contents/Resources/Tuesday.icns"

cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Tuesday</string>
  <key>CFBundleDisplayName</key><string>Tuesday</string>
  <key>CFBundleIdentifier</key><string>app.tuesday.Tuesday</string>
  <key>CFBundleExecutable</key><string>Tuesday</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleIconFile</key><string>Tuesday</string>
  <key>CFBundleShortVersionString</key><string>${version}</string>
  <key>CFBundleVersion</key><string>${version}</string>
  <key>LSMinimumSystemVersion</key><string>13.0</string>
  <key>LSApplicationCategoryType</key><string>public.app-category.productivity</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
</dict>
</plist>
PLIST

codesign --force --sign - "$app"
(cd dist && ditto -c -k --keepParent Tuesday.app Tuesday.zip)
echo "Built $app ($(du -sh "$app" | cut -f1)) and dist/Tuesday.zip"
