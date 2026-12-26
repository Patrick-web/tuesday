#!/usr/bin/env bash
# Store what GitHub needs to sign and notarise releases, as secrets only version
# tags can use.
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

# The "release" environment: only version tags (v*) can read its secrets.
repo=$(gh repo view --json nameWithOwner -q .nameWithOwner)
gh api -X PUT "repos/$repo/environments/release" --input - >/dev/null <<'JSON'
{"deployment_branch_policy": {"protected_branches": false, "custom_branch_policies": true}}
JSON
policies="repos/$repo/environments/release/deployment-branch-policies"
if ! gh api "$policies" -q '.branch_policies[] | "\(.type) \(.name)"' | grep -qx 'tag v\*'; then
  gh api -X POST "$policies" -f name='v*' -f type=tag >/dev/null
fi

base64 -i "$p12" | gh secret set --env release MACOS_CERTIFICATE
printf %s "$p12_password" | gh secret set --env release MACOS_CERTIFICATE_PASSWORD
printf %s "$apple_id" | gh secret set --env release APPLE_ID
printf %s "$apple_password" | gh secret set --env release APPLE_APP_PASSWORD
gh secret set --env release MINISIGN_KEY < "$key"
echo "Done. Delete the .p12, and keep a backup of $key: without it, installed copies can't be updated."
