<img src="crates/floe-ui/assets/floe-mark.png" alt="" width="48">

# Floe

A screen recorder with a native Rust/GPUI studio for Linux, Windows and macOS. Record the desktop, optionally with your microphone, choose how the pointer moves, and export an MP4. The source stays on disk. FFmpeg ships inside every package, so there is nothing else to install.

![Floe studio on a private X11 test desktop](docs/assets/studio.png)

## Install

Download a package from the [latest release](https://github.com/floe-app/desktop/releases/latest). `0.4.0` below stands for the version you downloaded.

**Linux (x86_64).** Recording needs an X11 session; on a Wayland desktop, pick an X11/Xorg session at login.

```bash
# Debian, Ubuntu, Mint, Pop!_OS
sudo apt install ./floe-0.4.0-linux-x86_64.deb

# Fedora, openSUSE, RHEL
sudo dnf install ./floe-0.4.0-linux-x86_64.rpm

# Any distribution, no root needed
chmod +x floe-0.4.0-linux-x86_64.AppImage
./floe-0.4.0-linux-x86_64.AppImage
```

The `.deb` and `.rpm` add Floe to the application menu and pull in the usual desktop libraries. A portable `floe-0.4.0-linux-x86_64.tar.gz` is also available: extract it and run `bin/floe`.

**Windows 10/11 (x64).** Run `floe-0.4.0-windows-x86_64.msi` for a Start menu entry and a clean uninstall, or extract `floe-0.4.0-windows-x86_64.zip` anywhere and run `floe.exe`. The builds are not code-signed yet, so SmartScreen may warn: choose **More info**, then **Run anyway**.

**macOS 12+ (Apple silicon, experimental).** Open `floe-0.4.0-macos-arm64.dmg` and drag Floe to Applications. The app is not notarized: open it once, then allow it in **System Settings → Privacy & Security**, and grant **Screen Recording** when asked.

Check a download against `SHA256SUMS` from the same release:

```bash
sha256sum --check --ignore-missing SHA256SUMS
```

## Record and export

1. Start a recording, switch to the app you want to show, and return to Floe to stop. Floe records the whole desktop, including Floe if it is visible. **R** starts and stops only while the studio has focus; it is not a global hotkey.
2. Select a take. **P** shows a real still from it; **E** exports a new MP4.
3. On Linux/X11 the pointer is part of the recorded video. On Windows, Floe records pointer position and left clicks separately, so you can change smoothing and click-to-zoom at export. The arrow in a Windows export is reconstructed, not a copy of every system cursor shape.

## Settings

**Settings…** in the studio header (Ctrl+, on Linux and Windows, ⌘, on macOS) holds everything there is to choose. Changes are saved at once and apply to the next recording or export.

| Setting | Choices | Default |
| --- | --- | --- |
| Resolution | 720p, 1080p, 1440p, native size | 1080p |
| Frame rate | 15, 24, 30, 60 fps | 30 fps |
| Quality | Standard, High, Maximum | High |
| Microphone | on, off | off |
| Takes folder | any folder | `Floe` in your videos folder |

The resolution is a box the desktop is fitted into before encoding, so larger desktops cost less encoder work without cropping away monitors; nothing is upscaled. Higher quality keeps more detail and makes larger files. With the microphone on, Floe records the default input device (DirectShow on Windows, ALSA on Linux, AVFoundation on macOS) into the take and copies it into the export.

Settings are stored as `settings.json` in `floe` under your config folder (`FLOE_CONFIG_DIR` overrides it). `FLOE_CAPTURE_NATIVE=1` still forces the native desktop size, and `FLOE_LIBRARY` still overrides the takes folder:

```bash
FLOE_CAPTURE_NATIVE=1 floe
```

## Recordings and diagnostics

The library is the takes folder from Settings, by default `Floe` in your videos folder (fallback `~/Videos/Floe`). Set `FLOE_LIBRARY` before launch to override it. A take appears in the library only after `take.json` has been written. Source video and pointer tracks stay local. Exports are H.264 MP4 files at the frame rate of the take, fitted inside the chosen resolution, with AAC audio when the take has a microphone track. Each recording gets a new folder, and exports never overwrite source media.

```
Take-…/
  source.mkv          captured desktop (Windows: no baked-in pointer)
  capture.log         live capture diagnostics
  take.json           capture settings, pointer data and duration
  renders/Take-…/
    decode.log        source read / decode diagnostics
    render.log        export diagnostics
    Floe.mp4          finished MP4
```

`decode.log` and `render.log` describe an **export**, not a recording. To report lag, say whether the desktop felt slow during capture, whether the source video stutters, or whether only the export looks wrong, and attach the text logs from that take and export. No video or pointer data is needed. [Windows comparison and local timing inspector](docs/WINDOWS-ACCEPTANCE.md).

Floe uses the `ffmpeg` and `ffprobe` that come with it. To use other builds, set `FLOE_FFMPEG_DIR` to a folder containing both (they need `libx264` and your platform's capture device).

## Build from source

Use the pinned Rust toolchain from `rust-toolchain.toml` (with [rustup](https://rustup.rs), run `rustup toolchain install` in the checkout). On Debian or Ubuntu:

```bash
git clone https://github.com/floe-app/desktop.git floe && cd floe
scripts/ci/install-linux-deps.sh        # GPUI build dependencies (apt)
scripts/ffmpeg.sh .ffmpeg               # build the bundled FFmpeg once (about 10 minutes)
export FLOE_FFMPEG_DIR="$PWD/.ffmpeg"   # or put any ffmpeg/ffprobe with libx264 on PATH
cargo test --workspace --locked
cargo run --locked -p floe
```

Release packages are built and tested by the [Package workflow](.github/workflows/package.yml); see [Release and packaging](docs/RELEASE.md) for running it yourself. Windows source builds need the MSVC build tools and the Windows SDK (release builds use its shader compiler). macOS builds need Xcode with the Metal toolchain.

**Platform notes.** Linux capture uses X11; **Wayland** sessions and **WSLg** work for the studio and engine tests, not for capture. The **macOS** AVFoundation backend is experimental: permissions, display selection and Retina capture still need more real-device testing. There is no microphone, system audio, global shortcut, timeline editor or window picker in this release.

[What's changed in 0.4.0](docs/releases/0.4.0.md) · [Design](docs/DESIGN.md) · [Release and packaging](docs/RELEASE.md) · [Roadmap](docs/ROADMAP.md)

## License

Floe is licensed under the [MIT License](LICENSE). The packages also include FFmpeg and x264 as separate programs under the GNU GPL version 3 or later; see [THIRD-PARTY-NOTICES.txt](packaging/THIRD-PARTY-NOTICES.txt).
