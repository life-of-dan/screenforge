<div align="center">

<!-- Hero demo. To swap in the inline video player: open README.md in the
     GitHub web editor, drag the demo .mp4 onto this spot, and replace this
     <a> block with the https://github.com/user-attachments/assets/... URL
     GitHub generates (on its own line). For a looping GIF instead, add
     src/assets/readme-demo.gif and point the <img> below at it. -->
<a href="https://x.com/arshi_mohib/status/2078530968659607593">
  <img src="src/assets/readme-banner.png" alt="Screenforge demo: a screen recording that zooms in and follows the cursor automatically" width="100%" />
</a>

<sub>▶ <a href="https://x.com/arshi_mohib/status/2078530968659607593">Watch the demo</a></sub>

# Screenforge

**Free, open-source screen recorder that zooms in and follows your cursor automatically.**

Record your screen, webcam and mic, polish it in a full timeline editor, and export a ready-to-share video. Free for commercial use, no account, no watermark.

[![Latest release](https://img.shields.io/github/v/release/screenforgeai/screenforge?label=release&color=d44523)](https://github.com/screenforgeai/screenforge/releases/latest)
[![License: AGPL v3](https://img.shields.io/badge/license-AGPL--3.0-blue.svg)](./LICENSE)
[![CI](https://github.com/screenforgeai/screenforge/actions/workflows/ci.yml/badge.svg)](https://github.com/screenforgeai/screenforge/actions/workflows/ci.yml)
[![Platform](https://img.shields.io/badge/platform-Linux%20%C2%B7%20Hyprland-lightgrey)](#install)

[![Rust](https://img.shields.io/badge/Rust-000000?logo=rust&logoColor=white)](https://www.rust-lang.org/)
[![Tauri](https://img.shields.io/badge/Tauri-2-24C8DB?logo=tauri&logoColor=white)](https://tauri.app/)
[![React](https://img.shields.io/badge/React-19-61DAFB?logo=react&logoColor=black)](https://react.dev/)
[![TypeScript](https://img.shields.io/badge/TypeScript-3178C6?logo=typescript&logoColor=white)](https://www.typescriptlang.org/)
[![FFmpeg](https://img.shields.io/badge/FFmpeg-007808?logo=ffmpeg&logoColor=white)](https://ffmpeg.org/)

[![Last commit](https://img.shields.io/github/last-commit/screenforgeai/screenforge)](https://github.com/screenforgeai/screenforge/commits/main)
[![Contributors](https://img.shields.io/github/contributors/screenforgeai/screenforge)](https://github.com/screenforgeai/screenforge/graphs/contributors)
[![Issues](https://img.shields.io/github/issues/screenforgeai/screenforge)](https://github.com/screenforgeai/screenforge/issues)
[![PRs welcome](https://img.shields.io/badge/PRs-welcome-brightgreen.svg)](./CONTRIBUTING.md)

[![GitHub stars](https://img.shields.io/github/stars/screenforgeai/screenforge?style=social)](https://github.com/screenforgeai/screenforge/stargazers)
[![Follow on X](https://img.shields.io/twitter/follow/arshi_mohib?style=social)](https://x.com/arshi_mohib)
[![Ko-fi](https://img.shields.io/badge/Ko--fi-support-FF5E5B?logo=ko-fi&logoColor=white)](https://ko-fi.com/mohibarshi)

[**Install**](#install) · [Website](https://screenforge.co) · [Features](#features) · [Contributing](#contributing)

</div>

---

## Why Screenforge

Making a good product demo or tutorial usually means recording, then spending an hour hand-keyframing zooms. Screenforge records where your cursor goes and what you click, and uses that to zoom and pan the video for you. You get a polished result straight out of the recorder, and you can still adjust every zoom on the timeline.

- **Automatic zoom and cursor tracking.** Clicks and typing drive smooth zooms that follow the cursor, so viewers always see what matters.
- **Fast, built-in captions.** Whisper transcription is part of the app, with word-level timing you can edit.
- **Actually free, including for commercial use.** No account, no watermark, no export limits, no "Pro" tier. Use it for client work, product demos and paid courses. The full app is open source under AGPL-3.0.
- **A real editor.** Multi-track timeline with zoom, camera, captions, text, masks, music and transitions.

## Install

Screenforge runs on Linux and records on [Hyprland](https://hypr.land). On Arch Linux, build a pacman package from a checkout. It needs `base-devel`, and Rust 1.90+, which may also come from rustup.

```bash
sudo pacman -S --needed base-devel bun rust nodejs
bun install
bun run make:arch -si    # builds the package, with what it needs, and installs it
```

The package lands in `out/make/pacman/x64/`. Remove the app with `sudo pacman -R screenforge`.

The macOS and Windows apps of before were built on Electron, which this branch no longer has. [The original project](https://github.com/screenforgeai/screenforge) still makes them. Why it changed, and what was measured, is in [`refactor.md`](./refactor.md).

## Features

### Recording
- Capture a full display, a single window, or a selected area
- Webcam and microphone, recorded alongside the screen
- Cursor tracking at 120 Hz with sub-pixel precision, plus click and keystroke logging that drive auto-zoom and the keyboard overlay
- Teleprompter: a floating, always-on-top script window while you record
- Import existing videos (MP4, MOV, WebM, AVI, MKV, M4V) to edit them too

### Editing
- **Zoom:** automatic cursor-following zoom or manual keyframed pans, with a cinematic mode (optical zoom, depth, tilt, motion blur, background fade)
- **Cursor:** 11 cursor styles, click ripples and sounds, motion blur, hide when idle
- **Camera:** square, horizontal or vertical shapes; overlay, side-panel and full-screen layouts; background blur and shadow
- **Frame and background:** solid colors, gradients, 14 built-in wallpapers or your own image, with padding, blur, rounded corners and shadow
- **Keyboard overlay:** shows shortcuts as you press them
- **Text clips** with full typography controls
- **Privacy masks:** blur or block out any region of the screen
- **Music:** import, loop, trim, set volume, fit to video length
- **Transitions:** 8 types (fade, slide, grow/shrink, blur)
- **Speed:** per-clip, 0.25x to 4x
- **Multi-track timeline:** trim, split and move every clip type, with audio waveforms
- **Undo/redo**, autosave, a project library, and style presets that save cursor, camera, frame and caption styling together

### Captions
- Transcription with Whisper (tiny, base, small or medium) on the GPU
- Word-level timing, click-to-edit segments, full styling
- Burn captions into the video

### Export
- MP4, MOV, WebM or GIF at 720p, 1080p or 4K, 20 to 60 fps
- Fast, balanced or high-quality presets and a configurable audio bitrate
- Frame-accurate rendering on the GPU, without a window

### Also
- Available in English, German, Spanish, French, Japanese, Korean and Portuguese
- No telemetry: no analytics, no error reporting, no identifiers. Feedback opens a GitHub issue for you to review and post

Ideas on the roadmap live in [`FEATURES.md`](./FEATURES.md).

## How it works

```
Record ──► Edit ──► Export
  │          │         │
  │          │         └─ crates/render draws each frame on the GPU, FFmpeg encodes it
  │          └─ React + Zustand editor, Pixi.js preview, undoable timeline
  └─ crates/capture: screen, sound, camera, pointer, clicks and keys
```

For a short tour, read [`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md).

| Layer | Technology |
|---|---|
| App framework | Tauri 2, in Rust |
| Editor | React 19, Tailwind CSS v4, Zustand |
| Rendering | wgpu (exports), Pixi.js (preview) |
| Video processing | FFmpeg, with the GPU's codecs |
| Transcription | whisper.cpp with Vulkan |
| Build | Vite, Cargo |
| Tests | Vitest, `cargo test`, and a run of the app on virtual displays |

## Build from source

**Prerequisites:** [Bun](https://bun.sh) 1.4+, Node.js 22.12+, Rust 1.90+, and on Arch:

```bash
sudo pacman -S --needed cmake clang webkit2gtk-4.1 gtk-layer-shell libinput \
  vulkan-headers shaderc ffmpeg libpulse gst-libav gst-plugins-good
bun install
bun run start
```

| Command | What it does |
|---|---|
| `bun run start` | Run in dev mode |
| `bun run build` | Build everything into `target/release/` |
| `bun run make:arch` | Build a pacman package (Arch Linux, x64) |
| `bun run lint`, `lint:rust` | ESLint, Clippy |
| `bun run format` | Prettier (Rust: `cargo fmt --all`) |
| `bun run test:unit`, `test:rust` | Unit tests |
| `bun run test:app` | Drive the app on virtual displays |
| `bun run build:mcp` | Only the MCP server |
| `bun run build:export` | Only the command line exporter |
| `bun run build:captions` | Only the caption engine, which is a command line tool too |

To try it on copies of your projects, set `SCREENFORGE_DATA_DIR` to a copy of `~/.config/Screenforge`.

## Recording on Hyprland

**Clicks and keys.** Hyprland tells no program about them, so they are read from `/dev/input`, which your user must be in the group `input` for: `sudo usermod -aG input $USER`, then log in again. Every program you run can then read your keyboard. Without it, recordings have the pointer's moves only. What you type is never recorded: only shortcuts and keys that are not text are named.

**Shortcuts.** F9 stops a recording. Others are bound in Hyprland, or run as commands (`screenforge record`, `stop`, `pause`, `screenshot`, `open`, `import`, `quit`):

```lua
hl.bind("ALT + SHIFT + R", hl.dsp.global("screenforge:record"))
hl.bind("ALT + SHIFT + S", hl.dsp.global("screenforge:stop"))
hl.bind("ALT + SHIFT + P", hl.dsp.global("screenforge:pause"))
hl.bind("ALT + SHIFT + A", hl.dsp.global("screenforge:screenshot"))
```

### Editing with Claude (MCP)

Screenforge has its own MCP server, so Claude can edit your projects: cut, change speed, add zooms, text and masks, caption them, and change the frame, cursor, camera, keyboard and caption settings. It can look at frames and export videos too.

```bash
bun run build:mcp        # needs Rust 1.90+; the pacman package has it as screenforge-mcp
claude mcp add screenforge -- "$PWD/target/release/screenforge-mcp"
```

Everything stays on this computer, except that captions download their model when you allow it. If a project is open, you see Claude's edits at once, and Ctrl+Z takes them back. Other projects are edited on disk. Each edit keeps the version before it, and Claude can undo too.

## Project layout

```
src/               The React editor
  store/           Zustand store with undo/redo
  lib/effects/     Zoom, frame, cursor, camera, keyboard, as the preview draws them
  locales/         Translations
crates/            Rust: the app, capture, renderer, captions, project model, MCP server
  app/bridge/      What the pages ask of the app
packaging/         Recipe of the pacman package
test/app/          Tests that drive the running app
docs/              How it works
```

## Contributing

Contributions are welcome, from bug reports to new effects.

- Read [`CONTRIBUTING.md`](./CONTRIBUTING.md) for setup, tests and the changeset workflow.
- Browse [open issues](https://github.com/screenforgeai/screenforge/issues) or open one to discuss a bigger change first.
- Translations are plain JSON in [`src/locales/`](./src/locales), a good first contribution.
- This project follows the [Contributor Covenant](./CODE_OF_CONDUCT.md).

Found a security issue? Please report it privately; see [`SECURITY.md`](./SECURITY.md).

## Support the project

- ⭐ Star the repo, it helps others find it
- Share what you make and tag [@arshi_mohib](https://x.com/arshi_mohib) on X
- Buy a coffee on [Ko-fi](https://ko-fi.com/mohibarshi)

## License

Screenforge is licensed under the [GNU Affero General Public License v3.0 or later](./LICENSE). Third-party licenses (FFmpeg, Geist, Whisper) are listed in [`THIRD_PARTY_NOTICES.md`](./THIRD_PARTY_NOTICES.md).

**The license covers the app, not your videos.** AGPL-3.0 sets the terms for copying, modifying and redistributing Screenforge itself: if you ship a modified version, you share its source under the same license. It places no limits on what you record or export. The videos you make are yours, for any use, commercial included.
