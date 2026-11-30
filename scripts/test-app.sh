#!/usr/bin/env bash
# Builds the Rust app and tries it on virtual displays: library, preview, captions and export on X11,
# and the first start and recording on a Hyprland of its own.
#
#   scripts/test-app.sh            with a GPU if there is one
#   SANDBOX_GPU=0 scripts/test-app.sh
set -euo pipefail
cd "$(dirname "${BASH_SOURCE[0]}")/.."

bunx vite build -c vite.app.config.mts --logLevel warn
cargo build -p screenforge-app --features bundled,inspect
cargo build -p screenforge-mcp
cargo build -p screenforge-capture --example pointer
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
built="$PWD/${CARGO_TARGET_DIR:-target}/debug"
timeout 300 scripts/app-sandbox.sh --bind "$work" \
  bun test/app/app.e2e.ts "$built/screenforge" "$built/screenforge-mcp" "$work"
if ! command -v Hyprland kwin_wayland grim ffplay > /dev/null; then
  echo "skipped recording: it needs Hyprland, kwin_wayland, grim and ffplay"
  exit 0
fi
mkdir "$work/first" "$work/record"
timeout 120 scripts/hypr-sandbox.sh --bind "$work/first" \
  bun test/app/first.e2e.ts "$built/screenforge" "$work/first"
timeout 300 scripts/hypr-sandbox.sh --bind "$work/record" \
  bun test/app/record.e2e.ts "$built/screenforge" "$built/examples/pointer" "$work/record"
