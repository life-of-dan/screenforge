#!/usr/bin/env bash
# Runs a command against a throwaway compositor that cannot reach your session.
#
#   scripts/hypr-sandbox.sh cargo run -p screenforge-capture --example list
#
# Code that speaks Wayland protocols must be tried here first: a compositor bug it hits ends the
# whole session, with every open app. Passing here is not proof: a real session has plugins. One
# adds seats of its own, and Hyprland 0.57.2 crashes when handed a pointer from one of those.
#
# The sandbox has no display socket, DRM card, seat, input device, terminal, D-Bus or home folder
# from outside: only a GPU render node, the system's files and this checkout, all read-only.
set -euo pipefail

if [[ $# -eq 0 ]]; then
  echo "usage: $0 command [argument...]" >&2
  exit 2
fi
for tool in bwrap Hyprland kwin_wayland dbus-run-session; do
  command -v "$tool" > /dev/null || { echo "$tool is not installed." >&2; exit 1; }
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK"/{home,run,tmp}
chmod 700 "$WORK/run"

# A plain config: no plugins, no start-up programs, no Xwayland.
cat > "$WORK/home/hyprland.conf" <<'CONF'
monitor = , 1280x720@60, auto, 1
xwayland { enabled = false }
misc { disable_hyprland_logo = true; disable_splash_rendering = true; force_default_wallpaper = 0 }
ecosystem { no_update_news = true; no_donation_nag = true }
CONF

cat > "$WORK/home/inside.sh" <<'INSIDE'
#!/usr/bin/env bash
# A check from the inside: refuse to start if any way out was left open.
for path in /run/user /run/dbus /run/seatd.sock /dev/input /dev/tty0 /dev/dri/card0 /dev/dri/card1; do
  [[ ! -e "$path" ]] || { echo "sandbox: $path is reachable, not starting" >&2; exit 70; }
done
[[ -z "${WAYLAND_DISPLAY:-}${DISPLAY:-}${DBUS_SESSION_BUS_ADDRESS:-}" ]] || exit 70

# Hyprland has no headless mode of its own, so a virtual KWin is the screen it draws on.
wait_for() { # wait_for <pid> <socket>
  for _ in $(seq 150); do
    [[ ! -S "$XDG_RUNTIME_DIR/$2" ]] || return 0
    kill -0 "$1" 2> /dev/null || return 1
    sleep 0.1
  done
  return 1
}
dbus-run-session -- kwin_wayland --virtual --width 1280 --height 720 --no-lockscreen \
  --no-global-shortcuts --socket sandbox-screen > "$HOME/kwin.log" 2>&1 &
screen=$!
if ! wait_for "$screen" sandbox-screen; then
  echo "sandbox: the virtual screen did not start:" >&2
  tail -12 "$HOME/kwin.log" >&2
  exit 71
fi
WAYLAND_DISPLAY=sandbox-screen Hyprland --config "$HOME/hyprland.conf" > "$HOME/hyprland.log" 2>&1 &
compositor=$!
if ! wait_for "$compositor" wayland-1; then
  echo "sandbox: Hyprland did not start:" >&2
  grep -iE 'critical|error|fail|what' "$HOME/hyprland.log" | tail -15 >&2
  exit 71
fi
sleep 1
export WAYLAND_DISPLAY=wayland-1
HYPRLAND_INSTANCE_SIGNATURE="$(ls "$XDG_RUNTIME_DIR/hypr" | head -1)"
export HYPRLAND_INSTANCE_SIGNATURE
status=0
"$@" || status=$?
if ! kill -0 "$compositor" 2> /dev/null; then
  echo "sandbox: THE COMPOSITOR CRASHED. Do not run this on a real session." >&2
  status=72
fi
kill "$compositor" "$screen" 2> /dev/null || true
exit "$status"
INSIDE
chmod +x "$WORK/home/inside.sh"

devices=(--dev-bind /dev/dri/renderD128 /dev/dri/renderD128)
for device in /dev/nvidia0 /dev/nvidiactl /dev/nvidia-modeset /dev/nvidia-uvm; do
  [[ ! -e "$device" ]] || devices+=(--dev-bind "$device" "$device")
done

bwrap --unshare-all --die-with-parent --new-session --clearenv \
  --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib /lib64 \
  --ro-bind /etc /etc --proc /proc --dev /dev "${devices[@]}" --ro-bind /sys /sys \
  --bind "$WORK/tmp" /tmp --bind "$WORK/home" /home/sandbox --bind "$WORK/run" /home/sandbox/run \
  --ro-bind "$ROOT" "$ROOT" --chdir "$ROOT" \
  --setenv HOME /home/sandbox --setenv XDG_RUNTIME_DIR /home/sandbox/run \
  --setenv PATH /usr/bin --setenv LANG C.UTF-8 \
  --setenv HYPRLAND_NO_SD_VARS 1 --setenv HYPRLAND_NO_SD_NOTIFY 1 --setenv HYPRLAND_NO_CRASHREPORTER 1 \
  /home/sandbox/inside.sh "$@"
