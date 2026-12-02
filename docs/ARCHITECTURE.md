# How Screenforge works

Screenforge is a Rust app whose windows are web pages. The pages are the editor. Rust does the
rest: it records, draws and exports videos, makes captions, and looks after files.

```
Record ──► Edit ──► Export
  │          │         │
  │          │         └─ crates/render draws each frame on the GPU, FFmpeg encodes it
  │          └─ src/: a React editor, previewed with Pixi.js
  └─ crates/capture: screen, sound, camera, pointer, clicks and keys
```

## Recording

`crates/capture` asks Hyprland for pictures of a monitor or a window. They stay on the GPU: a shader
turns them into the format that video uses, and FFmpeg encodes them with the GPU's encoder.

The pointer is **not** in the picture. Its moves are kept as a list, at 120 a second, so the editor
can draw a smooth cursor and zoom after it. Clicks and keys are in that list too.

| What | Where it comes from |
|---|---|
| Screens and windows | Hyprland's capture protocols |
| Pointer | Hyprland's own socket |
| Clicks, scrolls, keys | `/dev/input`. What you type is never recorded, only shortcuts |
| Sound and microphone | PipeWire or PulseAudio |
| Camera | FFmpeg, in a file of its own |

## Editing

The editor is React, with one Zustand store that has undo. It previews with Pixi.js. Recordings
larger than 1920 by 1200 get a smaller copy to preview, so that 4K plays smoothly.

A project is a JSON file: what was recorded, and every edit. The recording itself never changes.

## Exporting

`crates/render` reads the project and draws every frame on the GPU, without a window. FFmpeg decodes
the recording and encodes the video. Anything the renderer does not know is refused by name, so an
export is never quietly missing something.

## How the pages and Rust talk

A page calls `window.screenforge`. That is `crates/app/bridge`, which sends a message by name; the
names are in `crates/app/bridge/channels.ts`. `crates/app/src/router.rs` has a handler for each, which
a test checks.

## Claude

`crates/mcp` is a server that lets Claude edit projects. If a project is open, the edit is made in the
editor, as one step that Ctrl+Z takes back. See the [README](../README.md#editing-with-claude-mcp).

## Files

Everything is in `~/.config/Screenforge`, or where `SCREENFORGE_DATA_DIR` says. It is the folder the
Electron app of before used, so its projects are there.

More: [`CLAUDE.md`](../CLAUDE.md) has the rules for changing the code, and [`refactor.md`](../refactor.md)
what was decided, why, and what was measured.
