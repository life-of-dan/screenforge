#!/usr/bin/env bash
# Runs a command against a throwaway Hyprland that cannot reach your session. See sandbox.sh.
#
#   scripts/hypr-sandbox.sh [--bind FOLDER]... command [argument...]
exec "$(dirname "${BASH_SOURCE[0]}")/sandbox.sh" hyprland "$@"
