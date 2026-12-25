<div align="center">

<img src="crates/floe-ui/assets/floe-mark.png" alt="Floe logo" width="88">

# Floe

**A free, open-source screen recorder that zooms in on what you click and keeps the cursor smooth.**

[![CI](https://github.com/floe-app/desktop/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/floe-app/desktop/actions/workflows/ci.yml)
[![Latest release](https://img.shields.io/github/v/release/floe-app/desktop?label=release&color=4c8bf5)](https://github.com/floe-app/desktop/releases/latest)
[![License: MIT](https://img.shields.io/github/license/floe-app/desktop?color=2ea44f)](LICENSE)

[**Download**](https://github.com/floe-app/desktop/releases/latest) ·
[Roadmap](docs/ROADMAP.md) ·
[Contributing](.github/CONTRIBUTING.md) ·
[Report a bug](https://github.com/floe-app/desktop/issues/new/choose)

<br>

<img src="docs/assets/studio.png" alt="A .floe project open in the studio: the project controls, wide preview with playback, cut and timeline zoom controls, the icon rail and Look inspector, and the timeline with split clip segments and zoom blocks" width="860">

</div>

Floe records your screen for product demos, tutorials and bug reports. It zooms in where you click, follows the pointer and smooths its motion, so a recording is ready to share without a video editor.

> [!NOTE]
> Floe is in early development. Expect rough edges and changes between releases. [Bug reports and feedback](https://github.com/floe-app/desktop/issues) help a lot.

## Features

- **Auto-zoom and timeline editing.** The camera moves in on each click, follows the pointer and eases back out. Drag, resize, add, retarget or remove zoom blocks right on the timeline.
- **Smooth cursor.** The pointer is recorded apart from the video and redrawn without jitter, at the size you choose.
- **Studio.** Play a take with zoom, cursor, background, padding, corners and shadow applied, exactly as it will export. Trim its ends, cut out unwanted fragments with the scissors tool, and zoom the timeline for fine edits.
- **Non-destructive.** The original capture is kept. Every export is a new MP4 or animated GIF, so you can change the look and export again.
- **Local projects.** Each recording is a portable `.floe` folder. Nothing is uploaded.
- **Free and open source.** MIT licensed. No account and no subscription.
- **Microphone.** Record your voice with the screen.

## Download

Get the latest version from the [releases page](https://github.com/floe-app/desktop/releases/latest).

| Platform | Packages | Requirements |
| :-- | :-- | :-- |
| Windows x64 | `.msi` installer, portable `.zip` | Windows 10 or 11 |
| Linux x86_64 | `.deb`, `.rpm`, `.AppImage`, `.tar.gz` | glibc 2.35+, X11 session for recording |
| macOS Apple silicon | `macos-arm64.dmg` (experimental) | macOS 12.0+ |
| macOS Intel | `macos-x86_64.dmg` (experimental) | macOS 12.0+ |

On a Mac, check **About This Mac**. Choose `arm64` for an Apple chip or `x86_64` for an Intel processor. Both builds target macOS 12 (Monterey) or later, including macOS 14 (Sonoma). CI tests both builds on macOS 15 only.

Windows builds are unsigned. Mac builds are ad-hoc signed, not notarized. On Windows, if SmartScreen warns you, choose **More info**, then **Run anyway**. On macOS, open Floe once, allow it in **System Settings → Privacy & Security** and grant **Screen Recording** when asked.

## Working with projects

When no project is open, the [start screen](docs/assets/start.png) shows your recording settings and three actions. Choose **Record screen** (R), **Open project** (Ctrl+O or Cmd+O) or **Settings**. The editor appears when a recording opens.

Floe saves each recording in its own `.floe` folder under `Videos/Floe` by default. Change **Folder for new projects** in Settings. In the editor, the folder button opens another project, including an older `Take-…` folder. Click the project name to find the source or your latest export.

The trash button moves the whole project to **Floe Trash** beside it after confirmation. Move it back to restore it. To share only what viewers should see, send an exported MP4 or GIF, not the editable project. See [Floe projects](docs/PROJECTS.md) for the layout, sharing and recovery.

## Platform support

| | Windows | Linux | macOS |
| :-- | :-: | :-: | :-: |
| Screen recording | Yes | X11 only | Experimental |
| Microphone | Yes | Yes | Experimental |
| Auto-zoom and smooth cursor | Yes | X11 only | Experimental |

New takes record the pointer separately when native tracking is available. Older takes with the cursor in the video still support manual zooms. On X11, the default captures the entire desktop; individual displays are listed when `xrandr` is available.

## Roadmap

Next: system audio on Windows, recording a single window, square and vertical formats, and motion blur. See the full [roadmap](docs/ROADMAP.md).

## Contributing

Bug reports, testing on real hardware and pull requests are welcome. The [contributing guide](.github/CONTRIBUTING.md) covers building from source and running the tests. Report security issues as described in the [security policy](.github/SECURITY.md).

## License

Floe is released under the [MIT License](LICENSE). Release packages also contain third-party software under its own licenses, listed in [THIRD-PARTY-NOTICES.txt](packaging/THIRD-PARTY-NOTICES.txt).
