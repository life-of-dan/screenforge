#!/usr/bin/env bash
# Builds a pacman package (packaging/arch/PKGBUILD) of this checkout into
# out/make/pacman/x64. Extra arguments go to makepkg: `bun run make:arch -si`
# also installs what is missing to build it, and then the package itself.
# With --electron first, it packages the Electron app instead.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

recipe=arch
if [[ "${1:-}" == --electron ]]; then
  recipe=arch-electron
  shift
fi

if ! command -v makepkg > /dev/null; then
  echo "makepkg was not found. This build needs Arch Linux, with:" >&2
  echo "  sudo pacman -S --needed base-devel" >&2
  exit 1
fi

# Keeps makepkg's work and the package out of the source folders.
export BUILDDIR="$ROOT/.packaging-cache/$recipe"
export PKGDEST="$ROOT/out/make/pacman/x64"
mkdir -p "$BUILDDIR" "$PKGDEST"

cd "$ROOT/packaging/$recipe"
makepkg --force --clean "$@"

echo "==> Install it with:"
# --packagelist also lists a debug package when makepkg.conf asks for one.
makepkg --packagelist | while IFS= read -r package; do
  if [[ -f "$package" ]]; then
    echo "  sudo pacman -U $package"
  fi
done
