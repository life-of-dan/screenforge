#!/usr/bin/env bash
# Builds the Rust app and tries it on a virtual display: library, preview, captions, export.
#
#   scripts/test-app.sh            with a GPU if there is one
#   SANDBOX_GPU=0 scripts/test-app.sh
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

bunx vite build -c vite.app.config.mts --logLevel warn
cargo build -p screenforge-app --features bundled,inspect
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
timeout 300 scripts/app-sandbox.sh --bind "$work" \
  bun test/app/app.e2e.ts "$PWD/${CARGO_TARGET_DIR:-target}/debug/screenforge" "$work"
