# From Electron to Rust

The goal: Screenforge runs on Rust, does its picture work on the GPU, and is at its best on Arch
Linux with Hyprland. This file says what was decided and why, what is done, and what is left.

## Where it stands

| Part | State |
|---|---|
| bun instead of pnpm | Done |
| Telemetry removed | Done |
| Project model, edits, library (`crates/core`) | Done |
| MCP server (`crates/mcp`) | Done for editing. No frame previews or exports yet: they need the renderer |
| Thread placement (`core::threads`) | Done. Used as each part below moves over |
| Hyprland monitors, windows, pointer (`crates/hypr`) | Done. Not used by the app yet |
| Recording in Rust | Not started |
| Clicks, scrolls and keys on Wayland (evdev) | Not started |
| GPU renderer and export | Not started |
| Tauri app shell | Measured only |
| Captions on the GPU | Not started |
| Electron removed | Last, once the above match it |

Until then the Electron app is the app. macOS and Windows still run on it; nothing Rust has been
tried there.

## Decisions

**The editor stays React, in Tauri's webview; pictures leave the webview.** Measured on WebKitGTK
2.54, an RTX 4090 and Hyprland 0.57: WebGL2 works and 1080p video plays at 60 fps. But WebCodecs
refuses to encode H.264, HEVC and AV1, so today's export cannot run there. One 1080p frame takes
9.5 ms to upload to WebGL, which leaves nothing for 4K. There is no WebGPU. So decoding, composing
and encoding happen in Rust: hardware decode, wgpu, hardware encode.

**The webview needs a closer look before it ships.** With default settings one of two test runs hung
and the other was fine; with `__NV_DISABLE_EXPLICIT_SYNC=1` both were fine; with
`WEBKIT_DISABLE_DMABUF_RENDERER=1` both hung. The cause is not known. Few runs, one machine.

**Codecs run in FFmpeg processes**, with NVENC, VAAPI or Vulkan. Arch ships FFmpeg 9 and the bundled
one is 7.1; linking would tie a build to one of them.

**Screens are captured with `zwlr_screencopy`.** It made 300 of 300 copies in the sandbox at the
display's full rate.

**The pointer comes from Hyprland's IPC.** A cursor session would push moves instead of being asked,
but it is what the crash below came through, and asking 240 times a second costs little.

**The renderer is ported, not shared.** Preview and export should end up as one implementation that
also works without a window, so the MCP server can show Claude a frame. Until an effect is ported an
export that needs it must fail and say so, never leave it out.

**One edit path.** The app and Claude both go through `apply_edits`.

## The crash on 2026-11-30

A probe run on a live session crashed Hyprland 0.57.2 in `Screenshare::CCursorshareSession`. Its
watchdog brought it back in safe mode, where start-up commands do not run, so the shell and the
portals stayed down.

The cause: the Cua plugin adds two `wl_seat`s of its own, the probe kept the last seat it saw, and
so it asked for pointer cursor sessions with the plugin's pointer, which Hyprland takes for its own.
Reproduced in an isolated compositor with the plugin loaded: the same requests are fine with the
seat named `Hyprland` and end the compositor with `Cua-Agent-2`. Without the plugin there is one
seat, which is why a plain sandbox never showed it.

What follows from it: compositor code runs under `scripts/hypr-sandbox.sh` first, uses only the seat
named `Hyprland`, and is tried on the live session only after asking.

## Threads

On a hybrid CPU (here 8 fast and 12 efficiency cores) the kernel may move a capture thread to a slow
core in the middle of a recording. `Role::Realtime` keeps capture and the pointer on fast cores, one
per core; `Role::Background` keeps backups and thumbnails on efficiency cores; `Role::Pipeline` may
run anywhere. Bulk work uses a pool that leaves one core's worth of threads free.

## Found on the way

`splitMediaSegmentsAtTime` in `src/lib/helpers/segments.ts` ignores a segment's speed: splitting a
2x segment repeats part of it. `core::timeline::split_segments` does it right; the TypeScript one is
unchanged.
