<img src="crates/floe-ui/assets/floe-mark.png" alt="" width="48">

# Floe

A Windows-first screen recorder with a native Rust/GPUI studio. Record the desktop, choose how the pointer moves, and export a silent MP4. The source stays on disk. Version **0.2.0** removes the scene gallery: new recordings use the screen edge to edge, without a decorative backdrop.

![Floe studio on a private X11 test desktop](docs/assets/studio.png)

## Windows 11 quick start

1. Extract the whole `floe-0.2.0-windows-x86_64.zip` to one folder. Open PowerShell there. The runtime needs `ffmpeg.exe` and `ffprobe.exe` with `gdigrab` and `libx264`; if you don't already have the tools, run the first command below. The installer and preflight do not record your screen.

   ```powershell
   powershell -NoProfile -ExecutionPolicy Bypass -File .\install-ffmpeg-windows.ps1
   powershell -NoProfile -ExecutionPolicy Bypass -File .\check-windows.ps1
   .\floe.exe
   ```

2. Start a recording, switch to the app you want to show, and return to Floe to stop. Windows records the full virtual desktop, including Floe if it is visible. **R** starts/stops only when the studio has focus; it is not a global hotkey.
3. Select a take. **P** shows a real still from it; **E** exports a new MP4. Windows captures pointer position and left-clicks separately, so you can change smoothing and click-to-zoom for export. The arrow in a Windows export is reconstructed, not a copy of every system cursor shape.

## Recording quality and load

Capture targets 30 fps. By default larger desktops fit inside **1920 × 1080** before encoding. This reduces encoder work without cropping away monitors; on larger displays it trades source detail for less load. To keep native source size, set `$env:FLOE_CAPTURE_NATIVE = '1'` before launching Floe; close it and remove the variable to restore the default. The MP4 export size limit is independent of the source-size setting.

## Recordings and diagnostics

The library defaults to `Floe` under your OS video folder (fallback `~/Videos/Floe`). Set `FLOE_LIBRARY` before launch to choose another location. A take appears in the library only after `take.json` has been finalized. Source video and pointer tracks remain local. Exports are silent H.264 at 30 fps and fit within 1280 × 720. Recordings use a new folder; exports never overwrite source media.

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

`decode.log` and `render.log` describe an **export**, not a recording. Stop alone does not create an export job. To report lag, say whether the desktop felt slow during capture, whether the source video stutters, or whether only the export looks wrong. Include the text logs from that take and export. No video or pointer data is needed. [Windows comparison and local timing inspector](docs/WINDOWS-ACCEPTANCE.md).

## Build from source

Use the pinned Rust toolchain in `rust-toolchain.toml`. For Windows install the MSVC build tools and Windows SDK; release builds need the SDK shader compiler. Put the FFmpeg tools on `PATH` for tests and source builds that run the app.

```powershell
cargo test --workspace --locked
cargo run --locked -p floe
```

**Linux/X11** captures the X11 desktop with the pointer already in the video. For development, install dependencies using `scripts/ci/install-linux-deps.sh`. **WSLg/Wayland** is for preview or engine tests, not capture of the Windows host. **macOS** has an experimental AVFoundation backend; permission, display selection and Retina capture still need real-device testing. No microphone, system audio, global shortcut, timeline editor or window picker in this release.

[What's changed in 0.2.0](docs/releases/0.2.0.md) · [Design](docs/DESIGN.md) · [Release and packaging](docs/RELEASE.md) · [Roadmap](docs/ROADMAP.md)
