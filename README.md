<div align="center">

<img src="crates/floe-ui/assets/floe-mark.png" alt="Floe logo" width="88">

# Floe

**Screen recordings that zoom in on what you click and keep the cursor smooth.**

[![CI](https://github.com/floe-app/desktop/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/floe-app/desktop/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/floe-app/desktop?label=release&color=4c8bf5)](https://github.com/floe-app/desktop/releases/latest)
[![Platforms](https://img.shields.io/badge/platforms-Linux%20%7C%20Windows%20%7C%20macOS-555)](#download)
[![License: MIT](https://img.shields.io/github/license/floe-app/desktop?color=2ea44f)](LICENSE)

[**Download**](https://github.com/floe-app/desktop/releases/latest) ·
[Roadmap](docs/ROADMAP.md) ·
[Contributing](.github/CONTRIBUTING.md) ·
[Report a bug](https://github.com/floe-app/desktop/issues/new/choose)

<br>

<img src="docs/assets/studio.png" alt="The Floe studio: the takes list, a framed frame from the selected take with its scrubber, and the inspector for background, frame, cursor and zoom" width="860">

</div>

Floe is a desktop app for product demos, tutorials and bug reports. You record your screen as usual. When you export, Floe zooms in where you click, follows the pointer and smooths its motion, so the recording is ready to share without a video editor.

> [!NOTE]
> Floe is in early development. Expect rough edges and changes between releases. [Feedback and bug reports](https://github.com/floe-app/desktop/issues) help a lot.

## Features

- **Auto-zoom.** The camera moves in on each click, follows the pointer while you work and eases back out.
- **Smooth cursor.** Pointer motion is recorded separately from the video and redrawn without jitter. Smoothing and zoom can be changed at export time.
- **Non-destructive.** Each recording keeps its original capture. Every export is a new file, so you can export again with other settings.
- **Local.** Recordings stay in a folder on your computer. Nothing is uploaded.
- **Native.** Written in Rust on [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), with no browser engine.
- **Microphone.** Optionally record your voice with the screen.

## Download

Get the latest version from the [releases page](https://github.com/floe-app/desktop/releases/latest).

| Platform | Packages | Requirements |
| :-- | :-- | :-- |
| Windows x64 | `.msi` installer, portable `.zip` | Windows 10 or 11 |
| Linux x86_64 | `.deb`, `.rpm`, `.AppImage`, `.tar.gz` | glibc 2.35+, X11 session for recording |
| macOS Apple silicon | `.dmg` (experimental) | macOS 12+ |

Builds are not code-signed yet. On Windows, if SmartScreen warns you, choose **More info**, then **Run anyway**. On macOS, open Floe once, allow it in **System Settings → Privacy & Security** and grant **Screen Recording** when asked.

## Platform support

| | Windows | Linux | macOS |
| :-- | :-: | :-: | :-: |
| Screen recording | ✅ | ✅ X11 | 🧪 |
| Microphone | ✅ | ✅ | 🧪 |
| Auto-zoom and smooth cursor | ✅ | Not yet | Not yet |

🧪 experimental. On Linux the pointer is part of the captured video for now, so it cannot be smoothed or followed by the camera.

## Roadmap

Next up: system audio on Windows, window selection, a timeline with trimming and manual zoom editing, and code-signed builds. See the full [roadmap](docs/ROADMAP.md).

## Contributing

Bug reports, testing on real hardware and pull requests are welcome. Start with the [contributing guide](.github/CONTRIBUTING.md). To report a security issue, follow the [security policy](.github/SECURITY.md).

## License

Floe is released under the [MIT License](LICENSE). Release packages also contain third-party software under its own licenses, listed in [THIRD-PARTY-NOTICES.txt](packaging/THIRD-PARTY-NOTICES.txt).
