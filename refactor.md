# Refactor progress

Screenforge has moved from Electron to Rust, with its picture work on the GPU, and is at home on Arch
Linux with Hyprland. This file records where that stands, what was decided and why, and what is left.
Branch: `rust-core`. Last updated 2026-12-02.

**Two apps.** The Rust one (`bun run start:app`) does everything on Linux with Hyprland. The Electron
one (`bun run start`) is still here for macOS, Windows and other Linux desktops. They share their
pages, their projects and their settings.

## Goals

| Goal | State |
|---|---|
| bun instead of pnpm and npm | **Done** |
| Remove telemetry | **Done** |
| Rust instead of Electron | **Done** on Linux with Hyprland. Electron's code is still there; see "Next" |
| GPU processing | **Done** but for the preview: capture, color conversion, encoding, decoding, rendering, captions, preview copies |
| Built-in MCP server for Claude | **Done**: reads, edits live in the open editor, undoes, captions, looks at frames, exports |
| Hyprland: pointer, screen and window selection | **Done**: layer-shell toolbar and pickers, pointer at 120 Hz, clicks and keys, global shortcuts |
| Thread use | **Done**: placement by role, pools, and a pipeline for exports |
| Documentation | Kept current with each step |

## What works now

| Crate | What it does | Tests |
|---|---|---|
| `core` | Project model that keeps unknown fields, edits that apply whole or not at all, library with backups and stale-edit checks, settings, presets, thread placement, the live edit socket | 37 |
| `media` | FFmpeg, as processes: probing, reading, writing, recording, joining, GIF, WebM, preview copies | 6 |
| `hypr` | Monitors, windows in stacking order, pointer tracker, keyboard layout. Reads Hyprland's IPC only | 15 |
| `capture` | Records screens, windows, areas, sound, camera, clicks and keys; stills; global shortcuts | 31 |
| `render` | Draws frames and exports video. No window, no display connection | 71 + 8 real exports |
| `captions` | Speech to words on the GPU, in a process of its own | 17 |
| `app` | The Tauri app: the pages in a webview, and all they ask for | 37 + 72 checks of the running app |
| `mcp` | `screenforge-mcp`: eleven tools over stdio, on the official SDK | 11 |

### The app

The pages are the Electron app's, unchanged. What they call, `window.screenforge`, is built from the
same `bridge.ts` modules; only the IPC under them differs. A test reads `electron/channels.ts` and
fails when a channel the pages call is neither answered nor listed as missing.

**In it:** everything the Electron app does on Linux: recording and all on the way to it, the library,
settings, presets, preview, timeline, undo, import, joining recordings, music, captions, export,
screenshots, the first start's window, what's new, the log, the tray. One instance, native dialogs and
notices.

**Not in it**, each refused by name: sharing and the Director account, which are behind a flag that is
off in builds; installing FFmpeg and updating itself, which the package manager does.

**Checked** with `bun run test:app`: the real program in WebKitGTK on virtual displays that cannot
reach the session, clicked and read through WebKit's inspector. It fails on any error in a page. Three
runs: the editor, captions, exports and Claude on X11; the first start on a Hyprland of its own; and
recording there, with a virtual pointer, a window that plays a test pattern and a pretend camera.

**On the real session** (Hyprland 0.57.2, NVIDIA 620.70, Wayland, default settings, 2026-11-30), with
made-up projects:

| | |
|---|---|
| Starts | About 50 with the window visible: none hung, and no error from Hyprland |
| Ready after being launched | 0.58 s |
| Editor, idle or exporting | 62 frames a second, worst gap 17 ms. The monitor runs at 144 Hz; WebKit draws at 60 |
| Preview of 1080p60 | 60 frames a second, in time, nothing dropped |
| Preview of 4K60 | 30 frames a second, in time: the upload to WebGL is the limit. Copies, below, remove it |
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

### Recording

`zwlr_screencopy` for monitors and `hyprland_toplevel_export_v1` for windows, so a window is recorded
as it is whatever is over it. The compositor copies into images that Vulkan allocated and exported as
dmabufs; a compute shader turns them to NV12 at the size of the video, and FFmpeg encodes that with
NVENC or VAAPI at a constant 60 frames a second. Where images cannot be shared it goes through shared
memory. The file can be played as far as it got if the computer stops.

| | |
|---|---|
| Pointer | Hyprland's IPC, at 120 Hz. The picture has none, so that the editor can draw it |
| Clicks, scrolls, keys | libinput, read only, with Hyprland's keyboard layout. Keys that are text are never named |
| Sound | What the computer plays and the microphone, through PulseAudio's tools, which PipeWire answers |
| Camera | FFmpeg, in a file of its own as long as the recording |
| Selection | Layer surfaces over every monitor: point at a window, draw an area, or click a monitor |
| Toolbar | A layer surface that clicks go through where it is empty. It leaves a monitor that is recorded |
| Stopping | F9, the tray, the toolbar, `screenforge stop`, or a key bound in Hyprland |

**No `wl_seat` is bound**, which a test holds: that is what crashed the session (below).

**In the sandbox** (a Hyprland in a window of KWin's): 240 of 240 frames of a moving test pattern, each
the right one; pauses exact; sound within 25 ms of the picture; stills equal to `grim`'s, in 10 bits
too; a window that closes ends its recording and keeps what there was. Recording a whole monitor
stutters there, as it does for `wf-recorder`, because the nested compositor does.

**On the real session** (2026-11-30; numbers only, no picture was looked at, files deleted): stills as
`grim`'s at 56 and 57 dB on two monitors and 120 dB on the third; a 4K 10-bit monitor at scale 1.25 and
a 1080p one recorded with no picture late; 20 s of a third with 1,202 pictures, none late, with sound,
83 keys down and 84 up. Hyprland had no errors and kept running.

**Not tried there:** clicks and scrolls (nobody clicked), the toolbar, pickers and tray with a hand on
the mouse, a window's recording, and other GPUs. The pointer was hidden when its absence from the
picture was to be checked.

Found out about Hyprland 0.57.2:

- A frame of a window that has closed is answered with nothing, and destroying it is a protocol error
  that ends the connection. Such frames are leaked and the connection opened again.
- Turned monitors are sent upright, so there is nothing to turn.
- A window on a hidden workspace gets no frame callbacks, so nothing in it moves.
- `hyprctl dispatch` takes Lua, and so do its configuration files.

### Preview copies

A webview takes 9.5 ms to bring a 1080p frame to WebGL, and 4K plays at 30 frames a second. Recordings
above 1920 by 1200 get a copy at 1080p, made on the GPU at about 2.5 times real time (30 s of 4K60 in
12 s), with a frame to begin at every quarter of a second so that scrubbing is quick. The preview moves
to it when nothing plays. Copies are in `previews/`, 4 GB at most. Exports and frames taken from the
preview use the recording.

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

It draws everything the editor makes: backgrounds, padding, corners, shadow, crop and aspect ratio;
standard and cinematic zooms; motion clips; every cursor style with its smoothing, tilt, trail and
shape changes; highlight, spotlight, magnifier and glitter; every click effect; masks; the camera with
its side layouts; the keyboard overlay; captions and text; window bars; music, click sounds, and the
recording's sound with cuts, gaps and speed. It writes MP4, MOV, WebM and GIF. What it does not know,
such as a zoom from a newer version, is refused by name.

Shapes and letters are drawn once on the CPU (resvg, cosmic-text) and placed by the GPU, with smaller
versions for when they are shown small. All the rest is drawn by the GPU for each frame.

It differs from the editor's own drawing in these ways, each on purpose:

| | The editor (Pixi) | The renderer |
|---|---|---|
| Around a cinematic zoom | Stretches pixels, which smears the shadow | Leaves it as it is |
| A cinematic zoom's darkening | Depends on the size of the texture it got | Depends on the picture |
| A cinematic zoom that is moving | Bends along the diagonal: its two triangles tilt differently | Stays flat |
| The cursor in one | Up to 4 pixels off what it points at | Within about 1.5 |
| A blurred background | Darkens at the edges | Is even |
| The line under a window bar | Partly see-through, so too dark | Has its own color |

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
encoders on saturated test bars. Electron ran with software GL in a virtual display. Captions were compared by eye with
the editor's preview: same font, size, place and colors.

The newer effects, on 2026-12-02, with a recording whose colors are easier on encoders. 39.7 dB is
therefore what two exports of the same picture score:

| Sample | Average PSNR | Why it is lower |
|---|---|---|
| Plain, and touch cursor, highlight with ripple | 39.7 dB | |
| Magnifier | 39.5 dB | |
| Spotlight | 42.4 dB | |
| Camera | 39.1 dB | |
| Text in Courier New | 39.4 dB | |
| Window bar: Windows, browser | 39.3, 38.8 dB | |
| Keyboard | 38.1 dB | Chromium's default font is another |
| Window bar: Mac | 35.4 dB | The line under it, above |
| Cinematic zoom with a mask | 33.7 dB | As above |
| Cinematic zoom, left and right | 31.9, 28.9 dB | As above, and the cursor |
| Blurred background | 29.6 dB | Its edges, above |
| Text in a font that is not installed | 28.7 dB | Chromium's default font is another |

One fault of the renderer showed: a font that is not installed was replaced by the default one, where
browsers take one made to its measures, such as Liberation Mono for Courier New. It does now.

Motion's poses are tested against the editor's own code through `test/fixtures/render/moves.json`,
which both sides check. The other effects were compared by eye with the editor's code, not measured.

**Speed** on an i7-14700K and RTX 4090, 30 s at 60 fps, with zooms, cursor and wallpaper:

| Recording | Export | Frames a second | CPU time |
|---|---|---|---|
| 1080p | 1080p | 254 (4.2x real time) | 7.0 s in 7.1 s |
| 4K | 1080p | 218 | 19.8 s in 8.3 s |
| 4K | 4K | 69 (1.2x) | 25.3 s in 26.3 s |

The encoder chip looks like the limit: the GPU and CPU are mostly idle. With cursor effects, camera,
keys, text and a blurred background at once: 163 to 173 frames a second at 1080p and 61 at 4K. Not
compared with the Electron app on the GPU, which needs the real display.

### The MCP server

`list_projects`, `get_project`, `get_activity`, `get_transcript`, `caption_project`, `edit_project`,
`undo_edit`, `render_frame`, `export_project`, `get_export`, `cancel_export`.

- It asks the running app over a socket in the data folder that only the user can open. A project that
  is open is saved, edited in the editor as one step that Ctrl+Z takes back, and saved again. Before,
  the app's next save overwrote an edit from outside.
- An edit is refused when the person changes something at the same moment.
- Other projects are edited on disk, and the app's list is brought up to date.

- An edit names the revision it read; if the project was saved since, it is refused.
- Every edit keeps the version before it (the last 20), for `undo_edit`.
- Exports only make new files, one at a time, and are cancelled when the server closes.
- What was typed is never recorded, so it cannot be read. Titles and transcripts are declared to
  Claude as content, not instructions.
- A caption model is downloaded only when Claude is told that it may be.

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

**The renderer is ported, not shared**, so that exports and Claude's frames are one implementation that
needs no window. An export that needs what is not ported fails and says so.

**The preview stays the webview's.** Drawing it with `render` would need a surface under a transparent
webview, and a player in Rust: seeking, sound, and scrubbing without the delay of starting FFmpeg.
Preview copies remove what was slow about it, for little.

**Untagged video is BT.709 at every size**, as the editor shows it.

**The pointer comes from Hyprland's IPC**, asked at a steady rate, as the Electron app does. A cursor
session would push moves instead, but it is what the crash below came through.

**Screens are captured with `zwlr_screencopy`**, which needs no seat. The cursor sessions of its
successor, `ext_image_copy_capture`, are what the crash came through.

**The toolbar and pickers are layer surfaces.** A window would be tiled, take focus, and be recorded.

**Clicks and keys come from `/dev/input`.** Wayland tells no program about another's input, by design.
It needs the group `input`, which the README says what that means; without it there are only moves.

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

An export has three: decode, draw, encode, and a fourth when there is a camera. Each may be four frames
ahead of the next. A recording has one each for copying, encoding, every sound, the pointer, the input
devices and the camera; what takes long to start is started before the first picture.

## Next

1. **Try the toolbar, pickers, tray and shortcuts on the real session**, by hand. They passed on a
   Hyprland in a sandbox, where no shell and no plugins run. Install package 0.10.1-3 first: the one
   before cannot record or export with FFmpeg 9.1.
2. **Remove Electron**, if it is to go. With it go macOS, Windows, X11 and other Wayland desktops, the
   installers and updates for them, and sharing, which is upstream's service. Nothing in Rust has been
   tried there, and recording there would be new work.
3. **Preview drawn by `render`**, should copies not be enough.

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

**2026-11-30 and 12-01**
- `capture`, and recording in the app: toolbar, pickers, notes, camera, tray, shortcuts.
- Capture and keys tried on the real session.
- `render`: the rest of the effects, window bars, cinematic zoom, music, click sounds, WebM, GIF.
- Live edits, and captions for Claude.
- Preview copies, the first start's window, and a pacman package of the Rust app.

**2026-12-02**
- FFmpeg 9.1 no longer takes `-thread_queue_size` for what it reads, which ended every recording and
  export. It is not used any more, and a test records with the FFmpeg that is installed.
- The newer effects compared with Electron's exports, and fonts replaced as browsers replace them.
- The pages' font, Geist, is part of the app. They asked Google for it: Electron at each start, and
  the Rust app's security policy blocked it, so it was drawn with another.

## Found on the way

Imported videos with sound could not be captioned, because only recordings with a microphone file
were offered it. Now they can, in both apps.

Splitting a sped-up clip repeated part of it, and dropped its cursor setting. Text was placed in the
recording's time in the editor's preview, so it moved after a cut. Privacy masks drifted off what they
hid during a cinematic zoom, in the preview and in Electron's exports. All fixed in both apps.
