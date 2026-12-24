#!/bin/zsh
# One command that checks everything: formatting, lints, tests (including the column
# examples) and the app's font self-check. Run from anywhere: scripts/check.sh
set -e
# A failing step piped into grep must still fail the script.
setopt pipefail
cd "${0:A:h}/.."
step() { print -P "\n%B== $1%b" }

step "Formatting";       cargo fmt --all --check
step "Lints";            cargo clippy --workspace --all-targets -q -- -D warnings
step "Tests";            cargo test --workspace -q 2>&1 | grep -vE '^\s*$|^running 0 tests|0 passed; 0 failed'
step "Font self-check";  cargo build -q -p tuesday-app && TUESDAY_SELFCHECK=1 ./target/debug/tuesday
print -P "\n%F{green}%BAll checks passed.%b%f"
