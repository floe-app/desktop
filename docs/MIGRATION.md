# Migrating from the Tauri shell to native GPUI

The original `floe-app/desktop` app was a Tauri 2 + React prototype. This branch replaces it with a
native Rust workspace that renders with GPUI. There is no WebView, Node or Tauri runtime anymore.

## What the old app did

The Tauri prototype had one command, `record_screen`. It recorded 5 seconds of the main display at
720p and 60 fps with the `scap` crate and piped raw BGRA frames into an `ffmpeg` process (libx264,
yuv420p), writing an MP4 into the temp directory. The React UI was a single "Record" button.

The first native alpha added scenes, auto-zoom, cursor smoothing and non-destructive exports.
Version 0.2.0 removes the backdrop controls and uses a clean, edge-to-edge frame. See `docs/DESIGN.md` and `docs/ROADMAP.md`.

## How this branch is organised

1. Commits `build:` .. `ci:` add the native workspace (`crates/`), scripts and CI. They are written to be
   added next to the Tauri tree without touching it.
2. The final `build: retire legacy Tauri desktop shell` commit removes the Tauri entry points, the
   Vite/React frontend, `pnpm` files and the old Tauri release workflow. Nothing is lost: the old code
   stays in the history of `main` and can be restored with `git checkout <old-sha> -- src-tauri src`.

## Before merging

- Run `scripts/check-windows.ps1` on Windows and make sure `cargo test --workspace` and
  `cargo build --release -p floe` pass. This branch was authored without a Windows machine, so the
  first Windows run is the real acceptance test.
- Check that CI is green on the pull request.
- The app identifier `app.floe.desktop` and the product name `floe` from `tauri.conf.json` are not
  used by the native build yet. Add them when installers and auto-update are built.
- Check the project license before publishing binaries.

Releases are described in `docs/RELEASE.md`.
