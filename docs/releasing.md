# Releasing Tuesday

Push a tag such as `v0.4.0` (matching `version` in `Cargo.toml`, with notes in `docs/releases/v0.4.0.md`). GitHub builds, signs and publishes everything. Installed copies from 0.4.0 on then update themselves.

## Once: give GitHub the signing details

Run `scripts/release-secrets.sh` in a terminal. It asks for each value and stores it in the `release` environment, which only `v*` tags can use:

| Secret | What it is |
|---|---|
| `MACOS_CERTIFICATE`, `MACOS_CERTIFICATE_PASSWORD` | The Developer ID Application certificate, exported as a `.p12` |
| `APPLE_ID`, `APPLE_APP_PASSWORD` | The Apple Account and an app-specific password, for notarising |
| `MINISIGN_KEY` | The update signing key, from `~/.config/tuesday-release/minisign.key` |

A tag fails without them. Running the workflow by hand never gets them: it makes ad hoc signed builds and no release. The Mac app is signed in its own job, which runs no build code.

**Back up `minisign.key`.** Its public half is built into the app, so without it installed copies refuse every later update.

## What a release contains

- The downloads people use: two `.dmg`, a Windows `.zip` and a Linux `.tar.gz`.
- `Tuesday-…-windows-x86_64.exe`: the bare program, which the Windows updater swaps in.
- `latest.json`: what the app reads to find a new version. Written by `scripts/release-index.sh`.
- `*.minisig` and `SHA256SUMS`: the proof the app checks before installing.

The app reads the release GitHub marks as "latest", so a pre-release reaches nobody by itself.

## Changing a key or certificate

- **Update key:** ship a release, signed with the old key, whose app accepts both (call `minisign_public_key` twice in `crates/app/src/updater.rs`). Sign with the new one from the next release.
- **Apple team:** the Mac app only accepts team `Q79K8A6H7U`, so ship a release that accepts the new team first.

## Trying an update locally

Build with `TUESDAY_UPDATES=1` and `TUESDAY_UPDATE_FEED=http://127.0.0.1:8765/latest.json`, sign that app with the Developer ID, and serve a folder prepared by `scripts/release-index.sh <folder> <newer version> http://127.0.0.1:8765` (`ALLOW_MISSING=1` for one system only). Use a scratch `HOME` and `TUESDAY_DB`, so the trial never touches real data.
