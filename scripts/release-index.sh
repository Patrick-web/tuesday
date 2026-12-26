#!/usr/bin/env bash
# Write what the app's updater reads (crates/app/src/updater.rs) next to the downloads
# in a folder: a signature for each one, SHA256SUMS, and latest.json with its signature.
#
#   scripts/release-index.sh <folder> <version> [base url of the files]
#
# MINISIGN_KEY_FILE is the secret key (default ~/.config/tuesday-release/minisign.key).
# Each signature names the version, so an old file can't be passed off as a new one.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$1"
version=$2
base=${3:-https://github.com/Patrick-web/tuesday/releases/download/v$version}
key=${MINISIGN_KEY_FILE:-$HOME/.config/tuesday-release/minisign.key}
public=$(sed -n 's/^const PUBLIC_KEY: &str = "\(.*\)";$/\1/p' "$root/crates/app/src/updater.rs")

# minisign 2 makes another kind of signature unless told -E; older ones only know this kind.
ed=()
if minisign 2>&1 | grep -q -- '^-E '; then ed=(-E); fi
sign() {
  minisign -S ${ed[@]+"${ed[@]}"} -s "$key" -m "$1" -x "$1.minisig" -t "version:$version file:$1" >/dev/null
  # Fails the release if the key isn't the one built into the app.
  minisign -V -q -P "$public" -m "$1" -x "$1.minisig"
}

# File name ending, then the system, processor and format the app asks for.
assets='[]'
add() {
  local name="Tuesday-$version-$1"
  [[ -f $name ]] || { echo "missing: $name" >&2; [[ -n ${ALLOW_MISSING:-} ]] && return 0; exit 1; }
  sign "$name"
  assets=$(jq --arg name "$name" --arg url "$base/$name" --arg os "$2" --arg arch "$3" \
    --arg format "$4" --argjson size "$(wc -c <"$name")" \
    --arg sha "$(shasum -a 256 "$name" | cut -d' ' -f1)" \
    '. + [{name: $name, url: $url, os: $os, arch: $arch, format: $format, size: $size,
           sha256: $sha, signature_url: ($url + ".minisig")}]' <<<"$assets")
}
add macos-arm64.dmg macos aarch64 dmg
add macos-x86_64.dmg macos x86_64 dmg
add windows-x86_64.exe windows x86_64 exe
add linux-x86_64.tar.gz linux x86_64 tar.gz

shasum -a 256 $(ls | grep '^Tuesday-' | grep -v '\.minisig$') > SHA256SUMS
jq -n --arg version "$version" --argjson assets "$assets" \
  '{schema_version: 1, app_id: "app.tuesday.Tuesday", version: $version,
    release_url: ("https://github.com/Patrick-web/tuesday/releases/tag/v" + $version),
    assets: $assets}' > latest.json
sign latest.json
echo "Signed $(jq '.assets | length' latest.json) downloads for $version"
