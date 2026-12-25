# Contributing to Floe

Thanks for helping. Floe is in early development, so the most useful contributions right now are bug reports with logs, testing on real Windows and macOS machines, and small, focused pull requests.

- [Reporting bugs](#reporting-bugs)
- [Suggesting features](#suggesting-features)
- [Development setup](#development-setup)
- [Checks](#checks)
- [Project layout](#project-layout)
- [Commits](#commits)
- [Pull requests](#pull-requests)

For security issues, do not open a public issue. Follow the [security policy](SECURITY.md).

## Reporting bugs

Search the [existing issues](https://github.com/floe-app/desktop/issues) first, then open a [bug report](https://github.com/floe-app/desktop/issues/new?template=bug_report.yml).

For recording or export problems, say where the problem shows up. These are different bugs with different causes:

1. The desktop felt slow **while recording**.
2. The captured **`source.mkv`** stutters or is wrong.
3. Only the **exported MP4** looks wrong.

Attach the logs from the affected [project folder](../docs/PROJECTS.md). By default this is a `.floe` directory under `Videos/Floe`; older `Take-…` directories have the same contents:

```text
Floe 2026-12-25 21.24.00.floe/
├── source.mkv        captured screen (on Windows, without the pointer)
├── capture.log       capture diagnostics
├── take.json         scene, pointer data, duration and frame rate
└── renders/Take-…/
    ├── decode.log    export: reading the source
    ├── render.log    export: composing and encoding
    └── Floe.mp4      the exported video
```

The `.log` files contain no video or pointer data. Remove user and device names before posting them. We don't need the video, a screenshot or `take.json` unless we ask for them.

## Suggesting features

Check the [roadmap](../docs/ROADMAP.md) and open issues first. Then open a [feature request](https://github.com/floe-app/desktop/issues/new?template=feature_request.yml) that describes the problem you want solved, not only the solution. Please discuss larger changes in an issue before writing code, so the work fits the direction of the project.

## Development setup

Floe is a Rust workspace. The UI uses [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui) through [GPUI Kit](https://gpui-kit.com), and capture and export run FFmpeg.

**Requirements**

- [rustup](https://rustup.rs). The toolchain pinned in [`rust-toolchain.toml`](../rust-toolchain.toml) installs on the first build.
- Python 3, for the release and helper scripts.
- `ffmpeg` and `ffprobe` with libx264, for running the app and the tests (see below).
- Linux: the GPUI build dependencies. On Debian or Ubuntu, run `scripts/ci/install-linux-deps.sh`.
- Windows: the MSVC build tools and the Windows SDK.
- macOS: Xcode with the Metal toolchain, `pkg-config` and, on Intel, a current NASM (not `/usr/bin/nasm`). To match the packaged builds, run `export MACOSX_DEPLOYMENT_TARGET="$(cat scripts/macos-deployment-target)"` from the repository root before Cargo. Build natively for the Mac you want to test.

**FFmpeg.** `scripts/ffmpeg.sh` produces the same FFmpeg that the release packages use: it builds from pinned sources on Linux and macOS (about 10 minutes, once) and downloads a pinned build on Windows. Point Floe at it with `FLOE_FFMPEG_DIR`. Without that variable, Floe uses `ffmpeg` and `ffprobe` from `PATH`.

```bash
git clone https://github.com/floe-app/desktop.git floe && cd floe
scripts/ci/install-linux-deps.sh        # Debian/Ubuntu only
scripts/ffmpeg.sh .ffmpeg
export FLOE_FFMPEG_DIR="$PWD/.ffmpeg"
cargo run --locked -p floe
```

**Environment variables.** These are useful for keeping test runs away from your real recordings and settings.

| Variable | Effect |
| :-- | :-- |
| `FLOE_LIBRARY` | Parent folder for new projects and startup discovery, overriding Settings |
| `FLOE_CONFIG_DIR` | Folder for `settings.json` and cached capture capabilities |
| `FLOE_CAPTURE_NATIVE=1` | Always record at the native desktop size |
| `FLOE_FFMPEG_DIR` | Folder with the `ffmpeg` and `ffprobe` to use |

Recording works on Windows, Linux with X11, and experimentally on macOS. WSLg runs the studio and the tests but cannot record.

## Checks

CI runs these on every pull request. Run them before you push:

```bash
cargo fmt --all --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo build --workspace --all-targets --locked
cargo test --workspace --locked
python3 -m unittest discover -s scripts/release -p 'test_*.py'
python3 -m unittest discover -s scripts/tests -p 'test_*.py'
python3 scripts/release/check-tag.py --workspace-version
```

The tests need `ffmpeg` and `ffprobe` with libx264. Don't change versions in `Cargo.lock` or drop `--locked` to get a build through. Dependency updates belong in their own pull request.

## Project layout

| Path | Contents |
| :-- | :-- |
| [`crates/floe`](../crates/floe) | The application binary: window, icon and Windows resources |
| [`crates/floe-ui`](../crates/floe-ui) | The studio UI. `design.rs` holds every colour and size, `ui.rs` the shared pieces |
| [`crates/floe-capture`](../crates/floe-capture) | Capture, projects, settings, FFmpeg and export. `project.rs` handles `.floe` directories, `take.rs` holds the document format, `recording.rs` a live recording, `export.rs` the export |
| [`crates/floe-core`](../crates/floe-core) | UI-independent engine: cursor smoothing, auto-zoom, camera and scenes |
| [`scripts`](../scripts) | FFmpeg build, CI helpers, packaging and release checks |
| [`packaging`](../packaging) | Icons, desktop entry, installer resources and third-party notices |
| [`docs`](../docs) | Architecture, design, release process, roadmap and Windows acceptance tests |

Read [docs/ARCHITECTURE.md](../docs/ARCHITECTURE.md) before changing capture, export or the take format. It also lists the rules the code relies on. UI changes follow [docs/DESIGN.md](../docs/DESIGN.md).

## Commits

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/en/v1.0.0/):

```text
<type>(<scope>): <summary>

<body: what changed and why>
```

- **Types:** `feat`, `fix`, `perf`, `refactor`, `test`, `docs`, `build`, `ci`, `chore`.
- **Scopes:** usually the area you touched: `core`, `capture`, `export`, `ui`, `release`, `ci`, `readme`. Leave the scope out if no single area fits.
- Write the summary in the imperative mood and lower case, with no full stop, in about 72 characters or fewer: `fix(export): sample zoomed frames bilinearly`.
- Use the body to explain why the change is needed when the summary doesn't make it obvious.
- Mark breaking changes with `!` after the type or scope and a `BREAKING CHANGE:` footer.

Keep each commit to one logical change that builds and passes the checks.

## Pull requests

1. Fork the repository and create a branch from `main`, for example `fix/zoom-shimmer` or `feat/window-picker`.
2. Keep the pull request to one topic. Split unrelated changes into separate pull requests.
3. Add or update tests for behaviour changes. Update the docs if the change affects them.
4. Fill in the pull request template. Say which checks you ran and on which platforms. A Linux build or a cross-compiled check is not a test on Windows or macOS, and the hosted CI runner is not a performance result.
5. For UI changes, add a screenshot.

A maintainer reviews every pull request. CI must pass before merging.

Releases are made by maintainers; the process is described in [docs/RELEASE.md](../docs/RELEASE.md).

## License

By contributing, you agree that your contributions are licensed under the [MIT License](../LICENSE).
