#!/usr/bin/env bash
# Runs a command on a virtual X display that cannot reach your session. See sandbox.sh.
#
#   scripts/app-sandbox.sh [--bind FOLDER]... command [argument...]
exec "$(dirname "${BASH_SOURCE[0]}")/sandbox.sh" x11 "$@"
