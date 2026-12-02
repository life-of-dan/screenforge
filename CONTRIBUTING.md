# Contributing to Screenforge

Thanks for considering a contribution. This repository is the Screenforge
desktop app: a React editor in a Rust app, for Linux with Hyprland.
[`docs/ARCHITECTURE.md`](./docs/ARCHITECTURE.md) says how it works.

## Getting set up

See "Build from source" in the [README](./README.md#build-from-source).
Package settings live in `bunfig.toml` and `package.json`.

## Before opening a PR

```bash
bun run lint         # ESLint
bun run format       # Prettier write
bun run test:unit    # Vitest unit tests
bun run test:rust    # Rust tests (needs Rust 1.90+)
bun run lint:rust    # Clippy
bun run test:app     # The app on virtual displays
```

All of them should pass. The app's tests need `bwrap`, `Xvfb`, ImageMagick
and WebKitGTK 4.1, and those that record also Hyprland, `kwin_wayland`, `grim`
and `ffplay`. CI runs the linters, the unit tests and the Rust tests on every
PR, plus a secret scan that fails if a commit contains a credential.

The app has no telemetry: do not add any.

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
- What the pages ask of the app is named in `crates/app/bridge/channels.ts` and
  answered in `crates/app/src/router.rs`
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
