#!/usr/bin/env bash
# Build Tuesday.app, a zip of it and a .dmg in dist/.
# Fonts are compiled into the binary, so the bundle is the executable, Info.plist and
# the icon (made from assets/icon/Tuesday.svg by scripts/icon.sh).
#
# Signing:
# - With a "Developer ID Application" certificate in the keychain, the app and the
#   .dmg are signed with it (hardened runtime, secure timestamp).
# - With NOTARY_PROFILE set too (default "tuesday"; make it once with
#   `xcrun notarytool store-credentials tuesday --apple-id <you> --team-id <team>`),
#   both are notarised by Apple and stapled, so they open on any Mac with no warning.
# - NOTARY_KEYCHAIN names the keychain file holding that profile (GitHub builds).
# - PROGRAM=<file> packages a program that is already built, instead of building it.
# - REQUIRE_NOTARISED=1 stops the build when it can't be notarised (releases: the app's
#   updater refuses a Mac download that isn't signed by our team).
# - Without a certificate it falls back to an ad hoc signature (this Mac only).
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(grep -m1 '^version' Cargo.toml | cut -d'"' -f2)
# TARGET=x86_64-apple-darwin builds for Intel Macs from an Apple Silicon one.
target=${TARGET:-}
arch=${target%%-*}
arch=${arch:-$(uname -m)}
[[ $arch == aarch64 ]] && arch=arm64
app=dist/Tuesday.app
dmg="dist/Tuesday-${version}-macos-${arch}.dmg"
identity=${SIGN_ID:-$(security find-identity -v -p codesigning |
  sed -n 's/.*"\(Developer ID Application:[^"]*\)".*/\1/p' | head -1)}
profile=${NOTARY_PROFILE:-tuesday}
notary=(--keychain-profile "$profile")
[[ -n ${NOTARY_KEYCHAIN:-} ]] && notary+=(--keychain "$NOTARY_KEYCHAIN")
notarise=false
if [[ -n $identity ]] && xcrun notarytool history "${notary[@]}" >/dev/null 2>&1; then
  notarise=true
fi
if [[ ${REQUIRE_NOTARISED:-} == 1 ]] && ! $notarise; then
  echo "This build must be notarised, but the certificate or Apple login is missing" >&2
  exit 1
fi

# Packaged builds update themselves (crates/app/src/updater.rs); cargo builds don't.
export TUESDAY_UPDATES=1

if [[ -n ${PROGRAM:-} ]]; then
  bin=$PROGRAM
elif [[ -n $target ]]; then
  cargo build --release -p tuesday-app --target "$target"
  bin=target/$target/release/tuesday
else
  cargo build --release -p tuesday-app
  bin=target/release/tuesday
fi

rm -rf "$app" dist/Tuesday.zip "$dmg"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$bin" "$app/Contents/MacOS/Tuesday"
chmod 755 "$app/Contents/MacOS/Tuesday" # GitHub artifacts lose it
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

notarise_file() {
  echo "Notarising $1 (a few minutes)…"
  xcrun notarytool submit "$1" "${notary[@]}" --wait
}

if [[ -n $identity ]]; then
  echo "Signing with: $identity"
  codesign --force --options runtime --timestamp --sign "$identity" "$app"
else
  echo "No Developer ID certificate: signing ad hoc (this Mac only)"
  codesign --force --sign - "$app"
fi
codesign --verify --strict "$app"

if $notarise; then
  ditto -c -k --keepParent "$app" dist/notarise.zip
  notarise_file dist/notarise.zip
  rm dist/notarise.zip
  xcrun stapler staple "$app"
fi
(cd dist && ditto -c -k --keepParent Tuesday.app Tuesday.zip)

# A disk image to drag into Applications.
stage=$(mktemp -d)
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
hdiutil create -quiet -volname "Tuesday ${version}" -srcfolder "$stage" -ov -format UDZO "$dmg"
rm -rf "$stage"
if [[ -n $identity ]]; then
  codesign --force --timestamp --sign "$identity" "$dmg"
fi
if $notarise; then
  notarise_file "$dmg"
  xcrun stapler staple "$dmg"
  spctl --assess --type open --context context:primary-signature -v "$dmg"
fi

echo "Built $app ($(du -sh "$app" | cut -f1)), dist/Tuesday.zip and $dmg ($(du -sh "$dmg" | cut -f1))"
echo "Notarised: $notarise"
