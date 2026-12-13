# AGENTS.md

Instructions for coding agents working on Floe. Humans should start with the
[README](README.md) and the [contributing guide](.github/CONTRIBUTING.md); this file
adds what an agent needs to work here without guessing. The nearest `AGENTS.md`
wins: crates with their own rules have one next to their `Cargo.toml`.

## Project overview

Floe is a free, open-source screen recorder written in Rust. It records the screen
and the pointer, then a studio plays the take with automatic zoom on clicks, a
smoothed cursor and a framed look, and exports an MP4. Capture and export run
FFmpeg; the UI is [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui)
through GPUI Kit, imported as `gpui`.

| Crate | What lives there | Read first |
| :-- | :-- | :-- |
| `crates/floe-core` | Pure engine: cursor smoothing, zoom segments, camera, scenes (`Scene`, `Trim`). No UI, no I/O. | `src/scene.rs`, `src/zoom.rs` |
| `crates/floe-capture` | FFmpeg commands, take folders, settings, export, preview, playback, thumbnails | [`crates/floe-capture/AGENTS.md`](crates/floe-capture/AGENTS.md) |
| `crates/floe-ui` | The studio | [`crates/floe-ui/AGENTS.md`](crates/floe-ui/AGENTS.md) |
| `crates/floe` | The binary: window, icon, platform resources, the message when the window cannot open | `src/main.rs` |

Background reading, in this order when it applies: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)
before touching capture, export or the take format; [docs/DESIGN.md](docs/DESIGN.md)
before any UI change; [docs/RELEASE.md](docs/RELEASE.md) for releases.

## Setup

- The toolchain is pinned in `rust-toolchain.toml` (with `rustfmt` and `clippy`);
  `rustup` installs it on the first build. Edition 2024.
- FFmpeg with libx264 is required to run the app and the tests:
  `scripts/ffmpeg.sh .ffmpeg && export FLOE_FFMPEG_DIR="$PWD/.ffmpeg"`.
  Without `FLOE_FFMPEG_DIR`, `ffmpeg` and `ffprobe` come from `PATH`.
- Linux needs the GPUI build dependencies: `scripts/ci/install-linux-deps.sh`.
- Keep test runs away from real recordings with `FLOE_LIBRARY` and
  `FLOE_CONFIG_DIR` (see the contributing guide for every variable).

## Build and run

```bash
cargo run --locked --release -p floe       # the app; debug builds play back slowly
cargo build --workspace --all-targets --locked
```

`floe-ui` and `floe` pull in GPUI and need several GB of memory to compile. In a
small sandbox, work on `floe-core` and `floe-capture` locally and let CI compile the
UI; say so in your report rather than claiming the UI was built.

## Checks

CI runs exactly these on every pull request; all must pass.

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --all-targets --locked
cargo test --workspace --locked
python3 -m unittest discover -s scripts/release -p 'test_*.py'
python3 -m unittest discover -s scripts/tests -p 'test_*.py'
python3 scripts/release/check-tag.py --workspace-version
```

Faster loops while working:

```bash
cargo test -p floe-core --locked                      # engine only, seconds
cargo test -p floe-capture --test playback --locked   # one integration test file
cargo test -p floe-capture --locked -- trim           # tests whose name matches
cargo clippy -p floe-capture --all-targets --locked -- -D warnings
```

- Clippy runs with `-D warnings`: unused code, collapsible `if`s and similar fail CI.
  Code used only by tests goes behind `#[cfg(test)]`.
- Integration tests that touch FFmpeg build their own short take with
  `testsrc` in a scratch folder. Give every scratch folder a unique name
  (process id, time and a counter): tests run in parallel and clocks can be coarse.
- Never drop `--locked` or change versions in `Cargo.lock` to get a build through.
  Dependency updates are their own pull request.

## Code conventions

- `rustfmt` with edition 2024 decides formatting; do not hand-format.
- Doc comments say what a thing is for and the rule it keeps, in full sentences.
  Explain *why* a non-obvious number or order exists next to it.
- Errors shown to people are plain sentences that say what happened and what is
  unchanged ("Could not decode a thumbnail; the source is unchanged.").
- No `unwrap` or `expect` on input from disk, FFmpeg or the user outside tests;
  `expect` is fine for invariants the code itself guarantees, with the reason.
- Prefer one obvious source of truth: compute a value from its parts or measure it,
  rather than keeping a second copy in sync.

## Compatibility rules

- **Takes are never rewritten.** Export, preview, playback and thumbnails read a
  take; only the scene (`take.json`) is saved, atomically, and only on a user's
  change. New scene fields use `#[serde(default)]` and, when optional,
  `skip_serializing_if`, so older takes read and write unchanged.
- **The source is never cut.** Trimming, zoom and the look are applied at export
  time from the scene.
- **The studio shows what the export makes.** Preview and playback compose frames
  with the same `FrameLayout` and `Motion` as export; do not add a second renderer.

## Commits and pull requests

- [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):
  `type(scope): summary` in the imperative, lower case, no full stop, about 72
  characters. Scopes: `core`, `capture`, `export`, `ui`, `studio`, `release`, `ci`,
  `readme`, `docs`. The body explains what changed and why, in short bullets.
- One topic per pull request, with the template filled in: the problem, the
  changes, the tests, and neutral manual checks a reviewer can follow.
- UI pull requests include a sketch of the layout with its sizes in the
  description and a screenshot once it renders.
- Pull request text, issues and commit messages describe the change, not the
  process: no notes about which machine or sandbox something ran in, what could
  not be built locally, personal or test hardware, or requests aimed at a
  specific person. Put such notes in your report to whoever asked, not in the
  repository.

## Boundaries

**Always**
- Run the checks above that your environment can run, and report which ran where.
- Add or update tests with every behaviour change.
- Keep `main` green: land a change in one commit or in an order that builds at
  every step.

**Ask first**
- Adding or upgrading a dependency.
- Changing the take format, a public function of `floe-capture` used by the UI in
  a breaking way, the release workflow, or anything in `packaging/`.
- Changing the overall studio layout (regions, bars, columns) or `docs/DESIGN.md`.

**Never**
- Force-push to `main`, rewrite published tags, or delete release assets.
- Write into a take folder except through the scene save.
- Commit secrets, recordings, logs with user or device names, or `target/`.
- Report a check as passed that did not run.
