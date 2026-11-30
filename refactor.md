# Refactor progress

Screenforge is moving from Electron to Rust, with its picture work on the GPU, and is being made at
home on Arch Linux with Hyprland. This file records where that stands, what was decided and why, and
what is left. Branch: `rust-core`. Last updated 2026-11-30.

**Two apps.** The Rust one (`bun run start:app`) opens, plays, edits, captions, saves and exports
projects. The Electron one (`bun run start`) still does all of that and is the only one that
records. They share their pages, their projects and their settings.

## Goals

| Goal | State |
|---|---|
| bun instead of pnpm and npm | **Done** |
| Remove telemetry | **Done** |
| Built-in MCP server for Claude | **Working**: read, edit, undo, look at frames, export. Not live inside a running app |
| GPU processing | **Mostly done**: rendering, decoding, encoding, captions. The editor's preview is still drawn by the webview |
| Rust instead of Electron | **Part done**: the editor. Not recording, nor what is listed under "Not in the Rust app" |
| Hyprland: pointer, screen and window selection | **Part done**: the queries and tracker. No capture, not in the app |
| Thread use | **Part done**: placement and pools; used by exports |
| Documentation | Kept current with each step |

## What works now

| Crate | What it does | Tests |
|---|---|---|
| `core` | Project model that keeps unknown fields, edits that apply whole or not at all, library with backups and stale-edit checks, settings, presets, thread placement | 32 |
| `media` | FFmpeg, as processes: probing, reading, writing | 3 |
| `hypr` | Monitors, windows in stacking order, pointer tracker. Reads Hyprland's IPC only | 12 |
| `render` | Draws frames and exports video. No window, no display connection | 28 + 6 real exports |
| `captions` | Speech to words on the GPU, in a process of its own | 17 |
| `app` | The Tauri app: the pages in a webview, and all they ask for | 23 + 19 checks of the running app |
| `mcp` | `screenforge-mcp`: ten tools over stdio, on the official SDK | 10 |

### The app

The pages are the Electron app's, unchanged. What they call, `window.screenforge`, is built from the
same `bridge.ts` modules; only the IPC under them differs. A test reads `electron/channels.ts` and
fails when a channel the pages call is neither answered nor listed as missing.

**In it:** library, settings, presets, preview, timeline, undo, import, music, captions, export,
screenshots of the preview, what's new, the log. One instance, native dialogs and notices.

**Not in the Rust app**, each refused by name: recording and everything on the way to it (toolbar,
pickers, teleprompter, scene overlay, camera preview, screen shortcuts, tray), joining a second
recording, GIF and WebM exports, copying a picture to the clipboard, sharing and the Director
account, onboarding, installing FFmpeg, updating itself (the package manager does).

**Checked** with `bun run test:app`: the real program in WebKitGTK on a virtual display that cannot
reach the session, clicked and read through WebKit's inspector. It fails on any error in a page.

**On the real session** (Hyprland 0.57.2, NVIDIA 620.70, Wayland, default settings, 2026-11-30), with
made-up projects:

| | |
|---|---|
| Starts | About 50 with the window visible: none hung, and no error from Hyprland |
| Ready after being launched | 0.58 s |
| Editor, idle or exporting | 62 frames a second, worst gap 17 ms. The monitor runs at 144 Hz; WebKit draws at 60 |
| Preview of 1080p60 | 60 frames a second, in time, nothing dropped |
| Preview of 4K60 | 30 frames a second, in time: the upload to WebGL is the limit. "Preview" below removes it |
| Captions, 22 s of speech | 10.6 s with the model's download and the first run's shaders, then 0.5 s |
| Export | 22 s of 1080p60 in 5.5 s; 15 s of 4K60 in 13.5 s |
| Memory, 4K project open | 166 MB, and 950 MB in the page's process |
| Hidden and shown again, or started hidden | Draws at full rate at once |

Not tried: other monitors' scales, the file dialogs and a real mouse in the window, other GPUs.

It found two faults of WebKitGTK that the virtual display's checks had missed, both worked around and
now tested for:

- It stops a muted video it thinks no one can see. The editor's is never seen: it is drawn through
  WebGL. Clips with their sound off did not play, and reaching one froze the preview. Their volume is
  turned down instead (`src/lib/silence.ts`).
- Now and then it stops the first video after a cold start with everything buffered, about one time in
  six in the virtual display and never seen on the session. Pausing and playing again sets it going,
  which `crates/app/bridge/player.ts` does.

### Captions

whisper.cpp with Vulkan, so any vendor's GPU, with the CPU when that fails. Models (the Electron
app's sizes, 8-bit) are pinned to a revision and checked by SHA-256 when they are downloaded.

554 s of read speech (the 73 utterances of `librispeech_asr_dummy`, a second of silence between):

| | Time | Word error rate | Words shown during silence |
|---|---|---|---|
| Electron, base, CPU | 62.9 s | 11.3% | 40.3 s |
| **Rust, base, GPU** | **6.1 s** | 7.6% | 0.0 s |
| Rust, base, CPU (8 threads) | 29.9 s | 7.0% | 0.0 s |
| Electron, small, CPU | 116.5 s | 6.4% | 58.3 s |
| **Rust, small, GPU** | **9.0 s** | 4.3% | 0.0 s |

Electron's time is the transcription alone and the Rust ones the whole program. The Rust engine
searches five ways at once where Electron's takes the likeliest word, which is part of the better
score. The first run after a driver or app update also compiles shaders, about 6 s.

Word ends come from the model's attention. Starts come from the sound: the model has none, and the
Electron app shows its ends as starts, so its words come late. Against the sound of a speech whose 22
words were marked by hand, starts are off by 72 ms and ends by 51 ms on average.

### The renderer

It draws solid, gradient and wallpaper backgrounds, padding, corners, shadow, crop and aspect ratio,
standard zooms (following the cursor or fixed), motion clips, the default cursor with its smoothing,
tilt, motion trail and shape changes, click ripples, blur and solid masks, captions, sharpening,
cuts, gaps and speed, and the recording's sound.

**Compared with the Electron app.** The same fixtures were exported by both and compared in RGB. Size
and frame count were equal in every case.

| Fixture | Average PSNR | Lowest frame |
|---|---|---|
| Plain, 16:9 | 36.8 dB | 36.4 |
| Cuts and gaps | 38.6 dB | 36.3 |
| Area crop | 47.3 dB | 47.0 |
| 4:3 | 37.5 dB | 37.0 |
| Zooms, cursor, shape change, click ring | 36.7 dB | 35.9 |
| Motion: tilts, slides, fades, a push, an orbit | 43.7 dB | 39.6 |

The zoom and cursor score is the plain one's, so movement adds no difference; what remains is two
encoders on saturated test bars. Electron ran with software GL in a virtual display. Masks and
captions were not compared: Electron's test harness ignores them. Captions were compared by eye with
the editor's preview: same font, size, place and colors.

Motion's poses are tested against the editor's own code through `test/fixtures/render/moves.json`,
which both sides check.

**Speed** on an i7-14700K and RTX 4090, 30 s at 60 fps, with zooms, cursor and wallpaper:

| Recording | Export | Frames a second | CPU time |
|---|---|---|---|
| 1080p | 1080p | 254 (4.2x real time) | 7.0 s in 7.1 s |
| 4K | 1080p | 218 | 19.8 s in 8.3 s |
| 4K | 4K | 69 (1.2x) | 25.3 s in 26.3 s |

The encoder chip looks like the limit: the GPU and CPU are mostly idle. Not compared with the
Electron app on the GPU, which needs the real display.

**Not drawn yet**, so a project that needs one is refused with its name: text, camera, keyboard
overlay, music, cinematic zoom, window bar, blurred and custom backgrounds, other cursor styles and
effects, click effects other than ripple, click sounds.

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

**The webview hung in the spike and has not since.** Then, with default settings, one of two runs
hung; with `WEBKIT_DISABLE_DMABUF_RENDERER=1` both did. The app has not hung in about 50 starts. The
cause was never found: a run with the window on a hidden workspace looks the same from outside, as
nothing is drawn until it is shown, but whether that was it cannot be told any more.

**Recordings reach the pages over HTTP on the loopback interface.** WebKitGTK 2.54 refuses to play
video from any scheme of the app's own, ranges or not; it plays from HTTP and from blobs, and a blob
would hold the whole recording in memory. The server answers only requests with a secret made at
start-up, from the app's own pages, and only for media files.

**Captions run in a process of their own.** whisper.cpp ends the process it is in when the GPU driver
fails, and it has no other way to be stopped at once.

**The pages have a content security policy**, without `eval`, which Pixi needs replaced. Its own
replacement leaves every uniform block at 0 in 8.17, so tilts were not drawn; `crates/app/bridge/pixi.ts`
corrects it and says when it can go. Worth reporting to Pixi.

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

1. **Recording on Hyprland**: `zwlr_screencopy` to the GPU to NVENC, the pointer tracker, and clicks,
   scrolls and keys from evdev, which the Electron app could not see on Wayland at all.
2. **The rest of the effects**, in the order the refusals name them above, then GIF and WebM.
3. **Preview** drawn by `render` under the webview.
4. **Live MCP**: edits appear in the open editor, and Claude can caption a project.
5. **What is left of the app**: joining recordings, clipboard pictures, onboarding, sharing.
6. **Electron removed**, once the above match it, and its package replaced by the Rust app's. macOS
   and Windows still run on it, and no Rust has been tried there.

### Needs the real session

To be asked for each time, with work saved first:

- Recording a screen and a window, and the pointer's accuracy across three monitors.
- Reading clicks and keys from `/dev/input`.

## Log

**2026-11-29 and 30**
- bun: `bun.lock` migrated from pnpm's, CI and scripts converted.
- Telemetry: PostHog, the anonymous id, remote flags, the profile form, the usage toggle and the
  onboarding step that fed them. Feedback opens a filled-in GitHub issue.
- `core`, `hypr`, `mcp`, `render`, as above.
- The crash, its recovery and its cause. The Cua plugin's config error that followed it was fixed in
  its own repository: it set a key before Hyprland had loaded the plugin.

**2026-11-30, later**
- `captions`: transcription on the GPU. FFmpeg became a crate of its own, `media`.
- `app`: the editor in Tauri, with `scripts/app-sandbox.sh` to try it in and tests that drive it.
- `render`: motion clips, which every new recording has one of, and captions.
- The app on the real session, and the two faults of WebKitGTK that showed there.

## Found on the way

Imported videos with sound could not be captioned, because only recordings with a microphone file
were offered it. Now they can, in both apps.

`splitMediaSegmentsAtTime` in `src/lib/helpers/segments.ts` ignores a segment's speed: splitting a
2x segment repeats part of it. `core::timeline::split_segments` does it right; the TypeScript one is
unchanged.
