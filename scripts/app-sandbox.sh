#!/usr/bin/env bash
# Runs a command on a virtual display that cannot reach your session, to try the app in.
#
#   scripts/app-sandbox.sh [--bind FOLDER]... command [argument...]
#
# It has no display, D-Bus, input device, home folder or network from outside: only a GPU render
# node, the system's files and this checkout, read-only. --bind adds a folder it may write to.
# SANDBOX_GPU=0 draws on the CPU.
set -euo pipefail

binds=()
while [[ "${1:-}" == --bind ]]; do
  binds+=(--bind "$2" "$2")
  shift 2
done
if [[ $# -eq 0 ]]; then
  echo "usage: $0 [--bind FOLDER]... command [argument...]" >&2
  exit 2
fi
for tool in bwrap Xvfb dbus-run-session; do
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

Xvfb :7 -screen 0 1600x1000x24 -nolisten tcp > "$HOME/xvfb.log" 2>&1 &
screen=$!
for _ in $(seq 100); do
  [[ ! -S /tmp/.X11-unix/X7 ]] || break
  kill -0 "$screen" 2> /dev/null || { tail -5 "$HOME/xvfb.log" >&2; exit 71; }
  sleep 0.05
done
export DISPLAY=:7 GDK_BACKEND=x11 NO_AT_BRIDGE=1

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
status=0
"$@" || status=$?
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
  --setenv PATH /home/sandbox/bin:/usr/bin --setenv LANG C.UTF-8 \
  bash -c 'OUTSIDE_BUS="${DBUS_SESSION_BUS_ADDRESS:-}" exec dbus-run-session --config-file=/home/sandbox/bus.conf -- /home/sandbox/inside.sh "$@"' sandbox "$@"
