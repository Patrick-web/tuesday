#!/usr/bin/env bash
# Store what GitHub needs to sign and notarise releases, as repository secrets.
# Run it yourself, once: it asks for each value and sends it only to `gh secret set`.
#
# Before you start:
# 1. Keychain Access → My Certificates → "Developer ID Application" → Export as a .p12.
# 2. account.apple.com → Sign-In and Security → App-Specific Passwords → make one.
set -euo pipefail
cd "$(dirname "$0")/.."
key=${MINISIGN_KEY_FILE:-$HOME/.config/tuesday-release/minisign.key}
[[ -f $key ]] || { echo "No update signing key at $key" >&2; exit 1; }

read -rp "Path to the .p12 file: " p12
p12=${p12/#\~/$HOME}
[[ -f $p12 ]] || { echo "No file at $p12" >&2; exit 1; }
read -rsp "Password you gave the .p12: " p12_password; echo
read -rp "Apple Account email: " apple_id
read -rsp "App-specific password: " apple_password; echo

base64 -i "$p12" | gh secret set MACOS_CERTIFICATE
printf %s "$p12_password" | gh secret set MACOS_CERTIFICATE_PASSWORD
printf %s "$apple_id" | gh secret set APPLE_ID
printf %s "$apple_password" | gh secret set APPLE_APP_PASSWORD
gh secret set MINISIGN_KEY < "$key"
echo "Done. Delete the .p12, and keep a backup of $key: without it, installed copies can't be updated."
