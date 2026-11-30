# Contributing to Screenforge

Thanks for considering a contribution. This repository is the
Screenforge desktop app: a React editor in a Rust app (Linux) and an Electron
app (macOS, Windows, other Linux desktops). [`refactor.md`](./refactor.md) says
how they relate.

## Getting set up

**Prerequisites:** [Bun](https://bun.sh) 1.4+ and Node.js 22.12+ (Vite and
Vitest run on it). Package settings live in `bunfig.toml` and `package.json`.

```bash
git clone https://github.com/screenforgeai/screenforge.git
cd screenforge
bun install
bun run download:ffmpeg:linux    # Linux only — Windows: bun run download:ffmpeg:windows
cp .env.example .env   # optional — only needed for signing locally; never commit it
bun run start
```

macOS uses the FFmpeg build committed in `native/bin/ffmpeg/darwin-arm64/`;
Linux and Windows binaries are too large to commit, so they're downloaded.

## Before opening a PR

```bash
bun run lint         # ESLint
bun run format       # Prettier write
bun run test:unit    # Vitest unit tests
bun run test:export  # Export pipeline tests
bun run test:rust    # Rust tests (needs Rust 1.90+)
bun run lint:rust    # Clippy
bun run test:app     # The Rust app on virtual displays (Linux)
```

All of them should pass. The Rust app's tests need `bwrap`, `Xvfb`, ImageMagick
and WebKitGTK 4.1, and those that record also Hyprland, `kwin_wayland`, `grim`
and `ffplay`. CI runs the linters, the unit tests and the Rust tests on every
PR, plus a secret scan that fails if a commit contains a credential.

Release, signing and upload workflows only run in the upstream
`screenforgeai` repository — they're skipped in forks, and your fork's
builds ship with auto-update turned off. The app has no telemetry.

## Changesets

Releasable app-code changes need a changeset:

```bash
bun run changeset
```

Pick the appropriate bump (patch/minor/major) and describe the user-facing
change — this becomes the CHANGELOG entry. Docs-only or chore-only PRs
are exempt (CI checks for this automatically).

## Code conventions

The short version — see [`CLAUDE.md`](./CLAUDE.md) for the full architecture
writeup:

- Arrow function components only (`const Foo = () => ...`)
- IPC channels are declared in `electron/channels.ts`, main-process
  modules follow the `channel.ts` / `service.ts` / `bridge.ts` pattern
- Any user-visible, undoable state change goes through `commitEdit()` in
  the Zustand store
- Tailwind v4 with `sf-*` color tokens — no new hardcoded colors
- Icons go through `createIcon()` in `src/lib/icons.tsx`

## Reporting bugs / requesting features

Open a GitHub issue. For security vulnerabilities, see
[`SECURITY.md`](./SECURITY.md) instead — please don't file those
publicly.

## License

By contributing, you agree that your contributions will be licensed
under the project's [AGPL-3.0-or-later](./LICENSE) license.
