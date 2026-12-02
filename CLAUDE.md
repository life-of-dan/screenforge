# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Commands

```bash
bun run start              # Dev mode (Vite + cargo run)
bun run build              # Everything, in target/release (the caption engine needs CMake, libclang,
                           # Vulkan headers and glslc)
bun run make:arch          # A pacman package
bun run lint               # ESLint check
bun run lint:rust          # Clippy, warnings as errors
bun run format             # Prettier write
bun run format:check       # Check formatting without writing
bun run test:unit          # Vitest unit tests
bun run test:unit:watch    # Vitest watch mode
bun run test:rust          # Rust tests (cargo test --workspace)
bun run test:app           # Drives the app on virtual displays (needs bwrap, Xvfb, ImageMagick; to
                           # record too: Hyprland, kwin_wayland, grim, ffplay)
bun run build:mcp          # Only the MCP server: target/release/screenforge-mcp
bun run build:export       # Only command line export: target/release/screenforge-export
bun run build:captions     # Only the caption engine
```

Always run `bun run lint` and `bun run format` after writing TypeScript, and `cargo fmt --all` and
`bun run lint:rust` after writing Rust. Use bun, not npm or pnpm. The app has no telemetry: do not
add analytics, error reporting, identifiers or remote flags.

## Safety: never try compositor code on the live session

Code that speaks Wayland protocols (capture, toplevel export, layer-shell, virtual input) is tried
under `scripts/hypr-sandbox.sh`, a throwaway Hyprland that cannot reach the session. On 2026-11-30 a
probe crashed the live one and took every open app with it: it asked for `ext_image_copy_capture`
pointer cursor sessions with a pointer from a **plugin's** `wl_seat`. A session can have several
seats (the Cua plugin adds `Cua-Agent` and `Cua-Agent-2`), so use only the seat named `Hyprland`,
never the last one seen. `crates/capture` binds **no** seat at all, which a test holds; keep it so.
Passing in the sandbox is not proof: it has no plugins. Ask the user before any capture test on the
live session, and then look at numbers, not at what was captured. Reading Hyprland's IPC socket (`hyprctl -j`, `crates/hypr`) is
fine. The same goes for the app's window: try it under `scripts/app-sandbox.sh` (an X display with
no way out), and ask before starting it on the live session. There, use made-up projects
(`SCREENFORGE_DATA_DIR`) and a workspace that is empty and visible, take no focus, and check that it is
still visible: nothing is drawn on a hidden one, which looks like a hang.

## Architecture

A Rust app (Tauri) for Linux with Hyprland, whose windows are web pages. `src/` is the pages: a React
editor. `crates/` is the rest. There was an Electron app until `39f2005`; `refactor.md` has why it
went, the measurements and what is left.

### Rust crates (`crates/`)

| Crate | What it holds |
|---|---|
| `core` | Project model, timeline edits, on-disk library, settings, presets, thread placement. No screen, GPU or window |
| `media` | FFmpeg, as processes: probing, reading, writing |
| `hypr` | Hyprland's monitors, windows (by stacking order) and pointer. Reads its IPC socket only |
| `capture` | Records and takes stills on Hyprland: screens, windows, sound, camera, clicks, keys. Global shortcuts |
| `render` | Draws and exports on the GPU (wgpu, FFmpeg's hardware codecs). Opens no window or display |
| `captions` | Speech to words with whisper.cpp on the GPU. Builds without it; `screenforge-captions` needs the `vulkan` feature |
| `app` | The Tauri app: answers what the pages call, serves them recordings, opens their windows |
| `mcp` | `screenforge-mcp`, the MCP server Claude edits projects with |

- Every edit goes through `screenforge_core::apply_edits`: all operations or none. Add an operation
  there, not in `mcp`, so the app and Claude mean the same thing by it.
- Project structs keep what they do not know in `extra` (`#[serde(flatten)]`). Never drop it.
- Save through `Library::save_edit`, which checks the revision and keeps a backup.
- Threads start through `screenforge_core::threads::spawn` with a `Role`, which places them on
  fast or efficiency cores. Bulk work uses `threads::bulk_pool()`.
- In `mcp`, standard output carries the protocol: never print to it.
- `render` ports the math in `src/lib/effects/` and must match it. It draws everything the editor
  makes; what it does not know belongs in `scene::not_supported`, so an export refuses it by name
  instead of leaving it out.
- Pictures with shapes or letters are drawn on the CPU once (`ink`, `text`) and placed by the GPU as
  `Layer`s. The GPU keeps a layer's texture for as long as its `Arc` is held: do not draw one anew
  for each frame.
- `Scene::frame` builds on the frame before it: ask for frames in order.
- Real export tests skip without a GPU; `SCREENFORGE_REQUIRE_GPU=1` makes that a failure.
- FFmpeg drops options between versions and Arch ships the newest. Use as few as do, and test what
  runs it with the real one (`crates/media/tests`).
- Times are seconds. Timeline time and recording time differ once there are cuts or speed changes;
  convert with `MediaSegment::source_at`.

In `capture`:

- Frames stay on the GPU: the compositor copies into images that Vulkan allocated and shares, a
  compute shader makes NV12 of them, and FFmpeg encodes that. `SCREENFORGE_CAPTURE=memory` goes
  through shared memory instead.
- Never destroy a frame that failed or was not answered: Hyprland has forgotten it, so that is a
  protocol error. Leak it and open the connection again.
- Keys are named only when they are not text. What is typed must never reach a label, a log or a
  file. Device files are opened read-only.
- `examples/pointer` moves a virtual pointer, for the sandbox only.

In the app:

- Overlays (toolbar, pickers, notes, camera) are layer surfaces made by `overlay.rs`, over a whole
  monitor, with an input region where they can be clicked. Their namespace is `screenforge`.
- Edits from outside come through `live.rs` and are made in the editor (`src/lib/live-edits.ts`) when
  the project is open there. Writing an open project's file yourself loses to its next save.
- What the pages ask is `window.screenforge`: `crates/app/bridge/modules/` by feature, and `main.ts` for
  what needs more than a call. A name goes in `bridge/channels.ts` and, with its handler, in `ROUTES`
  in `router.rs`; a test holds that every one is answered. Handlers run on threads of their own and
  may block.
- Pages cannot play files from a scheme of the app's own in WebKitGTK. Always build file addresses
  with `createScreenforgeFileUrl`, which uses the app's media server.
- Never mute a video that plays off-screen: WebKitGTK stops it. Use `silence` from `src/lib/silence.ts`.
- The pages have a content security policy (`tauri.conf.json`): no `eval`, no inline scripts, nothing
  from other hosts. Fonts are in `src/assets/fonts/`, which `render` writes with too.
- Motion exists twice, in `src/lib/animation/` and `crates/render/src/moves.rs`. Both are tested
  against `test/fixtures/render/moves.json`; see `moves.golden.test.ts` for changing it.

### State Management

Single Zustand store at `src/store/index.ts`. Every mutation that should be undoable calls `commitEdit(label, mutator)`. History is stored as deep-cloned snapshots (not JSON), capped at 100 entries. Multiple related edits can be grouped with `beginHistoryGroup(key, label)` / `endHistoryGroup(key)` — use the same key for continuations (e.g. slider drag).

The editable slices (undo-tracked): `zoomClips`, `mediaSegments`, cursor settings, camera settings, keyboard settings, frame settings.

Non-editable UI state (`currentTime`, `selectedClip`, `activeWidget`, `focusMode`, etc.) is mutated directly without `commitEdit`.

Always use `useShallow` from `zustand/react/shallow` when selecting multiple values to avoid unnecessary re-renders.

The store state is serialized for project persistence — never store non-serializable values (functions, DOM nodes, class instances).

### Project Persistence

`src/components/ProjectPersistenceProvider.tsx` manages autosave (15s debounce), new-project title requirement, unsaved-change detection, and in-flight save deduplication. It communicates via `library:save` / `library:get-all` IPC channels.

Key context values: `isSaving`, `hasUnsavedChanges`, `isTitleRequired`, `flushPendingSave()`, `discardPendingSave()`, `setLoadedProject()`, `openTitleEditor()`.

When switching or deleting projects, always call `flushPendingSave()` first and check the return value — it returns `false` if the save failed or was cancelled.

### Data Flow

1. **Record**: `crates/capture` records picture, sound, pointer, clicks and keys → `recording:load` → the store's `loadRecordingSession()`
2. **Edit**: Zustand mutations → React re-renders the Pixi preview and the timeline
3. **Save**: Store state → `ProjectPersistenceProvider` → `library:save` → disk
4. **Export**: `useVideoExport` hands the project to `export:render` → `crates/render` draws it on the GPU, frame by frame → FFmpeg encodes it

### Effects Architecture

Each effect exists twice: for the preview in `src/lib/effects/*/pixi.ts`, and for exports in `crates/render`. A change to one needs the other. Where they differ on purpose is in `refactor.md`.

Effects are registered in order in `pixiEffectRegistry[]`. Render order matters: zoom → frame → cursor → camera → keyboard. Zoom wraps everything; cursor is not affected by zoom transforms.

Each effect subdirectory (`cursor/`, `frame/`, `zoom/`, `camera/`, `keyboard/`) contains its own analysis, rendering, and sometimes audio logic. Keep these self-contained.

### Canvas / Timeline

`src/components/Canvas/Canvas.tsx` hosts both `CanvasPreview` and `CanvasTimeline`.

`CanvasTimeline` uses `@xzdarcy/react-timeline-editor`. The indicators layer (mouse clicks, keyboard shortcuts) is rendered as an absolutely-positioned overlay (`z-index: 2`) rather than as timeline actions, because the library doesn't support custom rendering for that lane. The playhead cursor CSS is overridden in `src/index.css` under `.sf-timeline-wrapper` to ensure it renders above the indicators overlay.

Helpers for segment manipulation live in `src/lib/helpers/segments.ts` — always use these rather than mutating `mediaSegments` directly.

### UI Library and Icons

Components live in `src/lib/ui/`. Import from `src/lib/ui` (the index re-export), not from internal paths, except for `Button as ButtonWrapper` from `src/lib/ui/components/primitives/button` when you need `asChild`/`hoverScale`/`tapScale` props.

All icons are created via the `createIcon(hugeiconsIcon, displayName)` wrapper in `src/lib/icons.tsx`, sourced from `@hugeicons/core-free-icons`. To add a new icon: import the `*Icon` export from `@hugeicons/core-free-icons`, then add `export const IconFoo = createIcon(FooIcon, 'IconFoo')`. Props: `size` (default 24), `stroke` (strokeWidth, default 1.5), `color`.

### Styling

Tailwind v4 (`@import "tailwindcss"` in `index.css`). Do not use v3 syntax.

Use `sf-*` color tokens for all UI — these are CSS custom properties defined in `:root`:
- `sf-bg`, `sf-panel`, `sf-border`, `sf-border-lt` — backgrounds and borders
- `sf-primary`, `sf-secondary`, `sf-muted` — text hierarchy
- `sf-red`, `sf-green` — status colors

The primary accent color is `var(--primary)` (orange-red `#d44523`). Use `var(--primary)` or `text-primary`/`bg-primary` Tailwind classes. Avoid inventing new color values — map to existing tokens.

For nested rounded elements use `visual-concentric-radius`: inner radius = outer radius minus padding.

### ESLint Notes

- Arrow function components are enforced (`const Foo = () => ...`, not `function Foo()`)
- `src/lib/**` files are exempt from strict React/hooks rules (mutations allowed for effect rendering)
- Import resolution uses TypeScript path alias `src/*` → `src/*`

### Key Files

| File | Purpose |
|------|---------|
| `src/store/index.ts` | All editor state + undo/redo |
| `src/store/types.ts` | AppStore interface, HistorySnapshot, EditableStorePatch |
| `src/app.tsx` | App shell + global IPC event listeners |
| `crates/app/bridge/channels.ts` | The names of what pages ask and hear |
| `crates/app/bridge/main.ts` | Makes window.screenforge |
| `crates/app/src/router.rs` | Their handlers |
| `crates/app/src/recording.rs` | Recording, over `crates/capture` |
| `crates/render/src/scene.rs` | What is in each frame of a video |
| `src/components/ProjectPersistenceProvider.tsx` | Save/autosave lifecycle |
| `src/components/Canvas/Canvas.tsx` | Video preview + timeline editor |
| `src/lib/effects/` | Cursor, frame, zoom, camera, keyboard rendering |
| `src/lib/helpers/segments.ts` | Media segment manipulation helpers |
