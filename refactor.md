# Refactor progress

Screenforge is moving from Electron to Rust, with its picture work on the GPU, and is being made at
home on Arch Linux with Hyprland. This file records where that stands, what was decided and why, and
what is left. Branch: `rust-core`. Last updated 2026-11-30.

**Electron still runs the app.** The Rust parts work and are tested, but nothing in the app uses
them yet; the MCP server and `screenforge-export` do.

## Goals

| Goal | State |
|---|---|
| bun instead of pnpm and npm | **Done** |
| Remove telemetry | **Done** |
| Built-in MCP server for Claude | **Working**: read, edit, undo, look at frames, export. Not live inside a running app |
| GPU processing | **Part done**: rendering, decoding and encoding. Not captions |
| Rust instead of Electron | **Part done**: project core, renderer and export. No app shell, no recording |
| Hyprland: pointer, screen and window selection | **Part done**: the queries and tracker. No capture, not in the app |
| Thread use | **Part done**: placement and pools; used by exports |
| Documentation | Kept current with each step |

## What works now

| Crate | What it does | Tests |
|---|---|---|
| `core` | Project model that keeps unknown fields, edits that apply whole or not at all, library with backups and stale-edit checks, thread placement | 25 |
| `hypr` | Monitors, windows in stacking order, pointer tracker. Reads Hyprland's IPC only | 12 |
| `render` | Draws frames and exports video. No window, no display connection | 20 + 6 real exports |
| `mcp` | `screenforge-mcp`: ten tools over stdio, on the official SDK | 10 |

### The renderer

It draws solid, gradient and wallpaper backgrounds, padding, corners, shadow, crop and aspect ratio,
standard zooms (following the cursor or fixed), the default cursor with its smoothing, tilt, motion
trail and shape changes, click ripples, blur and solid masks, sharpening, cuts, gaps and speed, and
the recording's sound.

**Compared with the Electron app.** The same fixtures were exported by both and compared in RGB. Size
and frame count were equal in every case.

| Fixture | Average PSNR | Lowest frame |
|---|---|---|
| Plain, 16:9 | 36.8 dB | 36.4 |
| Cuts and gaps | 38.6 dB | 36.3 |
| Area crop | 47.3 dB | 47.0 |
| 4:3 | 37.5 dB | 37.0 |
| Zooms, cursor, shape change, click ring | 36.7 dB | 35.9 |

The zoom and cursor score is the plain one's, so movement adds no difference; what remains is two
encoders on saturated test bars. Electron ran with software GL in a virtual display. Masks were not
compared: Electron's test harness ignores them.

**Speed** on an i7-14700K and RTX 4090, 30 s at 60 fps, with zooms, cursor and wallpaper:

| Recording | Export | Frames a second | CPU time |
|---|---|---|---|
| 1080p | 1080p | 254 (4.2x real time) | 7.0 s in 7.1 s |
| 4K | 1080p | 218 | 19.8 s in 8.3 s |
| 4K | 4K | 69 (1.2x) | 25.3 s in 26.3 s |

The encoder chip looks like the limit: the GPU and CPU are mostly idle. Not compared with the
Electron app on the GPU, which needs the real display.

**Not drawn yet**, so a project that needs one is refused with its name: text, captions, camera,
keyboard overlay, motion clips, music, cinematic zoom, window bar, blurred and custom backgrounds,
other cursor styles and effects, click effects other than ripple, click sounds, old clip transitions.

### The MCP server

`list_projects`, `get_project`, `get_activity`, `get_transcript`, `edit_project`, `undo_edit`,
`render_frame`, `export_project`, `get_export`, `cancel_export`.

- An edit names the revision it read; if the project was saved since, it is refused.
- Every edit keeps the version before it (the last 20), for `undo_edit`.
- Exports only make new files, one at a time, and are cancelled when the server closes.
- What was typed is never recorded, so it cannot be read. Titles and transcripts are declared to
  Claude as content, not instructions.
- It works on saved files. A project open in the app must be saved and closed first.

## Decisions

**The editor stays React, in Tauri's webview; pictures leave the webview.** Measured on WebKitGTK
2.54, an RTX 4090 and Hyprland 0.57: WebGL2 works and 1080p video plays at 60 fps. But WebCodecs
refuses to encode H.264, HEVC and AV1, so today's export cannot run there. One 1080p frame takes
9.5 ms to upload to WebGL, which leaves nothing for 4K. There is no WebGPU.

**The webview needs a closer look before it ships.** With default settings one of two test runs hung
and the other was fine; with `__NV_DISABLE_EXPLICIT_SYNC=1` both were fine; with
`WEBKIT_DISABLE_DMABUF_RENDERER=1` both hung. The cause is not known. Few runs, one machine.

**Codecs run in FFmpeg processes**, with NVENC, VAAPI or x264, whichever really encodes a test clip.
Arch ships FFmpeg 9 and the bundled one is 7.1; linking would tie a build to one of them.

**The renderer is ported, not shared**, so that preview, export and Claude's frames become one
implementation that needs no window. An export that needs what is not ported fails and says so.

**Untagged video is BT.709 at every size**, as the editor shows it.

**The pointer comes from Hyprland's IPC**, asked at a steady rate, as the Electron app does. A cursor
session would push moves instead, but it is what the crash below came through.

**Screens will be captured with `zwlr_screencopy`.** It made 300 of 300 copies in the sandbox at the
display's full rate. Not built yet.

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

An export has three: decode, draw, encode. Each may be four frames ahead of the next.

## Next

1. **App shell.** Tauri, with the `window.screenforge` API served by Rust in place of the preload
   bridge, one module at a time: library, settings and presets first.
2. **Export in the app** through `render`, falling back to the old path for what is not drawn yet.
3. **Recording on Hyprland**: `zwlr_screencopy` to the GPU to NVENC, the pointer tracker, and clicks,
   scrolls and keys from evdev, which the Electron app could not see on Wayland at all.
4. **The rest of the effects**, in the order the refusals name them above.
5. **Preview** drawn by `render` under the webview.
6. **Captions** on the GPU.
7. **Live MCP**: edits appear in the open editor.
8. **Electron removed**, once the above match it. macOS and Windows still run on it, and no Rust has
   been tried there.

### Needs the real session

To be asked for each time, with work saved first:

- Recording a screen and a window, and the pointer's accuracy across three monitors.
- The app window in WebKitGTK, and the hang above.
- Reading clicks and keys from `/dev/input`.

## Log

**2026-11-29 and 30**
- bun: `bun.lock` migrated from pnpm's, CI and scripts converted.
- Telemetry: PostHog, the anonymous id, remote flags, the profile form, the usage toggle and the
  onboarding step that fed them. Feedback opens a filled-in GitHub issue.
- `core`, `hypr`, `mcp`, `render`, as above.
- The crash, its recovery and its cause. The Cua plugin's config error that followed it was fixed in
  its own repository: it set a key before Hyprland had loaded the plugin.

## Found on the way

`splitMediaSegmentsAtTime` in `src/lib/helpers/segments.ts` ignores a segment's speed: splitting a
2x segment repeats part of it. `core::timeline::split_segments` does it right; the TypeScript one is
unchanged.
