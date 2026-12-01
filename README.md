<div align="center">

<img src="crates/floe-ui/assets/floe-mark.png" alt="Floe logo" width="88">

# Floe

**A fast, local screen recorder with a native Rust studio for Linux, Windows and macOS.**

Record the desktop, keep the source on disk, and export a clean MP4. FFmpeg ships inside every package, so there is nothing else to install.

[![CI](https://github.com/floe-app/desktop/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/floe-app/desktop/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/floe-app/desktop?label=release&color=4c8bf5)](https://github.com/floe-app/desktop/releases/latest)
[![Downloads](https://img.shields.io/github/downloads/floe-app/desktop/total?color=4c8bf5)](https://github.com/floe-app/desktop/releases)
[![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20macOS-555)](#download)
[![Rust 1.100](https://img.shields.io/badge/rust-1.100-dea584?logo=rust&logoColor=white)](rust-toolchain.toml)
[![Built with GPUI](https://img.shields.io/badge/UI-GPUI-7c5cff)](https://github.com/zed-industries/zed/tree/main/crates/gpui)
[![License: MIT](https://img.shields.io/github/license/floe-app/desktop?color=2ea44f)](LICENSE)

[**Download**](https://github.com/floe-app/desktop/releases/latest) ·
[Quick start](#quick-start) ·
[Build from source](#build-from-source) ·
[Roadmap](docs/ROADMAP.md) ·
[Report a bug](https://github.com/floe-app/desktop/issues/new)

<br>

<img src="docs/assets/studio.png" alt="The Floe studio: takes list on the left, a frame from the selected take on the stage, and the record and export controls" width="860">

</div>

## Why Floe

- **Native and light.** The studio is written in Rust on [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), the GPU-accelerated UI framework behind the Zed editor. No browser engine, no Electron.
- **Local only.** Capture is local-only: takes, pointer data and exports stay in a folder you choose.
- **Source is never touched.** Every recording gets its own folder, and exports are written next to it, never over it.
- **Pointer control on Windows.** Floe records pointer position and clicks separately, so you can change cursor smoothing and click-to-zoom at export time.
- **Batteries included.** Each package bundles a pinned FFmpeg build with x264. Install, open, record.
- **Diagnosable.** Every take and export writes plain-text logs, so a lag report never needs your video.

## Download

Get the latest build from the [**releases page**](https://github.com/floe-app/desktop/releases/latest).

| Platform | Packages | Requirements |
| :-- | :-- | :-- |
| **Linux** x86_64 | `.deb`, `.rpm`, `.AppImage`, `.tar.gz` | glibc 2.35+ and an X11 session for recording |
| **Windows** x64 | `.msi` installer, portable `.zip` | Windows 10 or 11 |
| **macOS** Apple silicon | `.dmg` (experimental) | macOS 12+ |

<details>
<summary><b>Linux</b></summary>

```bash
# Debian, Ubuntu, Mint, Pop!_OS
sudo apt install ./floe-0.5.0-linux-x86_64.deb

# Fedora, openSUSE, RHEL
sudo dnf install ./floe-0.5.0-linux-x86_64.rpm

# Any distribution, no root needed
chmod +x floe-0.5.0-linux-x86_64.AppImage
./floe-0.5.0-linux-x86_64.AppImage
```

The `.deb` and `.rpm` add Floe to the application menu. The portable `.tar.gz` runs from `bin/floe` after extracting. Recording needs X11; on a Wayland desktop, choose an X11/Xorg session at login.

</details>

<details>
<summary><b>Windows</b></summary>

Run `floe-0.5.0-windows-x86_64.msi` for a Start menu entry and a clean uninstall, or extract the `.zip` anywhere and run `floe.exe`.

Builds are not code-signed yet, so SmartScreen may warn. Choose **More info**, then **Run anyway**.

</details>

<details>
<summary><b>macOS</b></summary>

Open `floe-0.5.0-macos-arm64.dmg` and drag Floe to Applications. The app is ad-hoc signed but not notarized: open it once, allow it in **System Settings → Privacy & Security**, and grant **Screen Recording** when asked.

</details>

Replace `0.5.0` with the version you downloaded. Every release includes `SHA256SUMS`:

```bash
sha256sum --check --ignore-missing SHA256SUMS
```

## Quick start

1. Press **Record**, switch to the app you want to show, and come back to Floe to stop. Floe records the whole desktop, including Floe itself if it is visible.
2. Pick the take in the **Takes** list. Its start time, length, frame rate and size are shown.
3. Press **Preview frame** to see a real still from the take, then **Export MP4**.

On Linux/X11 the pointer is part of the recorded video. On Windows, the pointer is drawn at export from the recorded track, using the arrow shape rather than every system cursor.

### Keyboard shortcuts

Shortcuts work while the studio window has focus. They are not global hotkeys.

| Key | Action |
| :-- | :-- |
| <kbd>R</kbd> | Start or stop recording |
| <kbd>P</kbd> | Preview a frame from the selected take |
| <kbd>E</kbd> | Export the selected take to MP4 |
| <kbd>↑</kbd> <kbd>↓</kbd> <kbd>Home</kbd> <kbd>End</kbd> | Move through the takes list |
| <kbd>Ctrl</kbd>+<kbd>,</kbd> (<kbd>⌘</kbd>+<kbd>,</kbd> on macOS) | Open Settings |

## Settings

Changes save immediately and apply to the next recording or export.

| Setting | Choices | Default |
| :-- | :-- | :-- |
| Resolution | 720p, 1080p, 1440p, native size | 1080p |
| Frame rate | 15, 24, 30, 60 fps | 30 fps |
| Quality | Standard, High, Maximum | High |
| Microphone | On, Off | Off |
| Takes folder | Any folder | `Floe` in your Videos folder |

Resolution is a box the desktop is fitted into before encoding: large desktops cost less encoder time, nothing is cropped and nothing is upscaled. With the microphone on, Floe records the default input device (DirectShow on Windows, ALSA on Linux, AVFoundation on macOS) and carries it into the export as AAC.

<details>
<summary><b>Environment variables</b></summary>

| Variable | Effect |
| :-- | :-- |
| `FLOE_LIBRARY` | Override the takes folder |
| `FLOE_CONFIG_DIR` | Override where `settings.json` is stored |
| `FLOE_CAPTURE_NATIVE=1` | Always record at the native desktop size |
| `FLOE_FFMPEG_DIR` | Use another `ffmpeg` and `ffprobe` (they need `libx264` and your platform's capture device) |

</details>

## How takes are stored

Each recording is a self-contained folder in the takes folder. A take appears in the studio once `take.json` is written.

```text
Take-…/
├── source.mkv        captured desktop (Windows: without a baked-in pointer)
├── capture.log       live capture diagnostics
├── take.json         capture settings, pointer data and duration
└── renders/Take-…/
    ├── decode.log    source read and decode diagnostics
    ├── render.log    export diagnostics
    └── Floe.mp4      the finished H.264 MP4
```

**Reporting lag?** Say whether the desktop felt slow while recording, whether `source.mkv` stutters, or whether only the export looks wrong, and attach the `.log` files from that take. No video or pointer data is needed. On Windows, see the [recording acceptance guide](docs/WINDOWS-ACCEPTANCE.md).

## Build from source

Floe uses the Rust toolchain pinned in [`rust-toolchain.toml`](rust-toolchain.toml); with [rustup](https://rustup.rs) it installs on first build. On Debian or Ubuntu:

```bash
git clone https://github.com/floe-app/desktop.git floe && cd floe
scripts/ci/install-linux-deps.sh        # GPUI build dependencies (apt)
scripts/ffmpeg.sh .ffmpeg               # build the bundled FFmpeg once (about 10 minutes)
export FLOE_FFMPEG_DIR="$PWD/.ffmpeg"   # or put any ffmpeg/ffprobe with libx264 on PATH
cargo run --locked -p floe
```

Windows builds need the MSVC build tools and the Windows SDK. macOS builds need Xcode with the Metal toolchain.

| Command | Purpose |
| :-- | :-- |
| `cargo run --locked -p floe` | Run the studio |
| `cargo test --workspace --locked` | Run all tests |
| `cargo clippy --workspace --all-targets -- -D warnings` | Lint, as CI does |
| `cargo fmt --check` | Check formatting |

Release packages are built and smoke-tested by the [Package workflow](.github/workflows/package.yml). See [Release and packaging](docs/RELEASE.md) to build them yourself.

### Project layout

| Path | What lives there |
| :-- | :-- |
| [`crates/floe`](crates/floe) | The application binary and window setup |
| [`crates/floe-ui`](crates/floe-ui) | The GPUI studio: top bar, takes list, stage, settings and design system |
| [`crates/floe-capture`](crates/floe-capture) | Local full-desktop capture, take folders and MP4 export through FFmpeg |
| [`crates/floe-core`](crates/floe-core) | UI-independent engine: cursor smoothing, auto-zoom, camera and scenes |
| [`scripts`](scripts) | FFmpeg build, CI helpers, packaging and release checks |
| [`packaging`](packaging) | Icons, desktop entries, installer resources and third-party notices |
| [`docs`](docs) | Design, release process, roadmap and Windows acceptance |

## Platform status

| | Linux | Windows | macOS |
| :-- | :-: | :-: | :-: |
| Studio | ✅ X11 and Wayland | ✅ | ✅ |
| Desktop capture | ✅ X11 only | ✅ | 🧪 Experimental |
| Microphone | ✅ | ✅ | 🧪 |
| Cursor smoothing and click-to-zoom | Pointer baked into video | ✅ | Not yet |

WSLg runs the studio and engine tests but cannot capture. Not available yet: system audio, global shortcuts, a timeline editor and a window picker. See the [roadmap](docs/ROADMAP.md) for what comes next.

## Documentation

- [Design](docs/DESIGN.md): how the studio looks and behaves
- [Release and packaging](docs/RELEASE.md): building, testing and publishing packages
- [Windows recording acceptance](docs/WINDOWS-ACCEPTANCE.md): checking recording performance on Windows
- [Roadmap](docs/ROADMAP.md): planned features

## License

Floe is released under the [MIT License](LICENSE). Packages also include FFmpeg and x264 as separate programs under the GNU GPL version 3 or later; see [THIRD-PARTY-NOTICES.txt](packaging/THIRD-PARTY-NOTICES.txt).
