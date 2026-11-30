#!/usr/bin/env bash
# Runs a command on a throwaway display that cannot reach your session.
#
#   scripts/sandbox.sh x11|hyprland [--bind FOLDER]... command [argument...]
#
# x11 is Xvfb. hyprland is a Hyprland of its own, drawing on a virtual screen: code that speaks
# Wayland protocols must be tried there first, as a compositor bug it hits ends the whole session,
# with every open app. Passing is not proof: a real session has plugins. One adds seats of its own,
# and Hyprland 0.57.2 crashes when handed a pointer from one of those.
#
# There is no display, D-Bus, seat, input device, terminal, home folder or network from outside:
# only a GPU render node, the system's files and this checkout, read-only. --bind adds a folder it
# may write to. SANDBOX_GPU=0 draws on the CPU.
set -euo pipefail

kind="${1:-}"
[[ "$kind" != x11 && "$kind" != hyprland ]] || shift
binds=()
while [[ "${1:-}" == --bind ]]; do
  binds+=(--bind "$2" "$2")
  shift 2
done
if [[ $# -eq 0 || ("$kind" != x11 && "$kind" != hyprland) ]]; then
  echo "usage: $0 x11|hyprland [--bind FOLDER]... command [argument...]" >&2
  exit 2
fi
tools=(bwrap dbus-run-session)
[[ "$kind" != x11 ]] || tools+=(Xvfb)
[[ "$kind" != hyprland ]] || tools+=(Hyprland kwin_wayland)
for tool in "${tools[@]}"; do
  command -v "$tool" > /dev/null || { echo "$tool is not installed." >&2; exit 1; }
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK"/{home,run,tmp}
chmod 700 "$WORK/run"

# A bus of its own that starts nothing: no portals, no keyring, no notifications.
cat > "$WORK/home/bus.conf" <<'BUS'
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
  "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <type>session</type>
  <listen>unix:tmpdir=/tmp</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
BUS

# No plugins, no start-up programs, no Xwayland.
cat > "$WORK/home/hyprland.lua" <<'CONF'
hl.monitor({ output = "", mode = "1280x720@60", position = "auto", scale = 1 })
hl.config({
  xwayland = { enabled = false },
  misc = { disable_hyprland_logo = true, disable_splash_rendering = true, force_default_wallpaper = 0 },
  ecosystem = { no_update_news = true, no_donation_nag = true },
})
CONF

cat > "$WORK/home/inside.sh" <<'INSIDE'
#!/usr/bin/env bash
# A check from the inside: refuse to start if any way out was left open.
for path in /run/user /run/dbus /run/seatd.sock /dev/input /dev/tty0 /dev/dri/card0 /dev/dri/card1; do
  [[ ! -e "$path" ]] || { echo "sandbox: $path is reachable, not starting" >&2; exit 70; }
done
[[ -z "${WAYLAND_DISPLAY:-}${DISPLAY:-}${OUTSIDE_BUS:-}" ]] || {
  echo "sandbox: a display or bus from outside is reachable, not starting" >&2
  exit 70
}

wait_for() { # wait_for <pid> <socket>
  for _ in $(seq 150); do
    [[ ! -S "$2" ]] || return 0
    kill -0 "$1" 2> /dev/null || return 1
    sleep 0.1
  done
  return 1
}

if [[ "$SANDBOX_KIND" == x11 ]]; then
  Xvfb :7 -screen 0 1600x1000x24 -nolisten tcp > "$HOME/xvfb.log" 2>&1 &
  screen=$!
  wait_for "$screen" /tmp/.X11-unix/X7 || { tail -5 "$HOME/xvfb.log" >&2; exit 71; }
  export DISPLAY=:7 GDK_BACKEND=x11
else
  # Hyprland has no headless mode of its own, so a virtual KWin is the screen it draws on.
  dbus-run-session -- kwin_wayland --virtual --width 1280 --height 720 --no-lockscreen \
    --no-global-shortcuts --socket sandbox-screen > "$HOME/kwin.log" 2>&1 &
  screen=$!
  if ! wait_for "$screen" "$XDG_RUNTIME_DIR/sandbox-screen"; then
    echo "sandbox: the virtual screen did not start:" >&2
    tail -12 "$HOME/kwin.log" >&2
    exit 71
  fi
  WAYLAND_DISPLAY=sandbox-screen Hyprland --config "$HOME/hyprland.lua" > "$HOME/hyprland.log" 2>&1 &
  compositor=$!
  if ! wait_for "$compositor" "$XDG_RUNTIME_DIR/wayland-1"; then
    echo "sandbox: Hyprland did not start:" >&2
    grep -iE 'critical|error|fail|what' "$HOME/hyprland.log" | tail -15 >&2
    exit 71
  fi
  sleep 1
  export WAYLAND_DISPLAY=wayland-1 GDK_BACKEND=wayland
  HYPRLAND_INSTANCE_SIGNATURE="$(ls "$XDG_RUNTIME_DIR/hypr" | head -1)"
  export HYPRLAND_INSTANCE_SIGNATURE
fi

# A sound server that plays into nothing: without one, video stalls now and then in WebKitGTK.
if command -v pipewire pipewire-pulse wireplumber > /dev/null; then
  for server in pipewire wireplumber pipewire-pulse; do
    "$server" > "$HOME/$server.log" 2>&1 &
    sleep 0.3
  done
  for _ in $(seq 50); do
    [[ ! -S "$XDG_RUNTIME_DIR/pulse/native" ]] || break
    sleep 0.05
  done
  pw-cli create-node adapter '{ factory.name = support.null-audio-sink node.name = nowhere
    media.class = Audio/Sink object.linger = true audio.position = [ FL FR ] }' > /dev/null 2>&1 || true
fi

export NO_AT_BRIDGE=1
status=0
"$@" || status=$?
if [[ -n "${compositor:-}" ]]; then
  if ! kill -0 "$compositor" 2> /dev/null; then
    echo "sandbox: THE COMPOSITOR CRASHED. Do not run this on a real session." >&2
    status=72
  fi
  kill "$compositor" 2> /dev/null || true
fi
kill "$screen" 2> /dev/null || true
exit "$status"
INSIDE
chmod +x "$WORK/home/inside.sh"

devices=()
if [[ "${SANDBOX_GPU:-1}" != 0 ]]; then
  for device in /dev/dri/renderD128 /dev/nvidia0 /dev/nvidiactl /dev/nvidia-modeset /dev/nvidia-uvm; do
    [[ ! -e "$device" ]] || devices+=(--dev-bind "$device" "$device")
  done
fi
bun="$(command -v bun || true)"
[[ -z "$bun" ]] || binds+=(--ro-bind "$(readlink -f "$bun")" /home/sandbox/bin/bun)
# What the command is told; nothing else of the environment is.
settings=()
for name in $(compgen -e); do
  case "$name" in
    SCREENFORGE_* | SANDBOX_* | WEBKIT_* | RUST_BACKTRACE | RUST_LOG | LIBGL_ALWAYS_SOFTWARE | __NV_* | __GLX_* | __EGL_*)
      settings+=(--setenv "$name" "${!name}") ;;
  esac
done

bwrap --unshare-all --die-with-parent --new-session --clearenv \
  --ro-bind /usr /usr --symlink usr/bin /bin --symlink usr/lib /lib --symlink usr/lib /lib64 \
  --ro-bind /etc /etc --proc /proc --dev /dev "${devices[@]}" --ro-bind /sys /sys \
  --bind "$WORK/tmp" /tmp --bind "$WORK/tmp" /var/tmp --bind "$WORK/home" /home/sandbox --bind "$WORK/run" /home/sandbox/run \
  --ro-bind "$ROOT" "$ROOT" "${binds[@]}" --chdir "$ROOT" "${settings[@]}" \
  --setenv HOME /home/sandbox --setenv XDG_RUNTIME_DIR /home/sandbox/run \
  --setenv PATH /home/sandbox/bin:/usr/bin --setenv LANG C.UTF-8 --setenv SANDBOX_KIND "$kind" \
  --setenv HYPRLAND_NO_SD_VARS 1 --setenv HYPRLAND_NO_SD_NOTIFY 1 --setenv HYPRLAND_NO_CRASHREPORTER 1 \
  bash -c 'OUTSIDE_BUS="${DBUS_SESSION_BUS_ADDRESS:-}" exec dbus-run-session --config-file=/home/sandbox/bus.conf -- /home/sandbox/inside.sh "$@"' sandbox "$@"
