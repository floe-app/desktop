# Floe / Capture studio

A Windows-first screen recorder in Rust with a native GPUI studio. Record once, then try a different backdrop or pointer treatment without overwriting the original. This is the `0.1.0-alpha.1` foundation, not feature parity with Screen Studio.

![Native GPUI studio on Linux/X11 with the default Blue Hour scene](docs/assets/studio.png)

## Try it on Windows x64

1. Install an FFmpeg build containing `ffmpeg.exe`, `ffprobe.exe`, `gdigrab` and `libx264`. Both executables must be on PATH. The [FFmpeg project lists Windows builds](https://www.ffmpeg.org/download.html); [Gyan's essentials package](https://www.gyan.dev/ffmpeg/builds/) includes the encoder. Reopen your shell after setting PATH.
2. With a packaged test build: extract the zip, run `check-windows.ps1` in PowerShell, then launch `floe.exe`. With source: install [Rust/MSVC build tools](https://learn.microsoft.com/en-us/windows/dev-environment/rust/setup), include the Windows SDK, and run the commands below from this directory. Release builds use the SDK shader compiler `fxc.exe`.
3. Keep **Blue Hour** or choose another scene. Press **Start recording**. Switch to the app you want to demonstrate, move the pointer and left-click a few targets. Return to Floe and press **Stop recording**. The Windows backend records the full virtual desktop, including Floe if it is visible. Shortcuts are local to the studio, not system-wide.
4. Pick **Preview take** for a real still rendered with the current scene. Select a different preset, enable or disable **Click to zoom** and **Smooth cursor**, and preview again. **Export styled MP4** writes a separate file. **Show export** reveals the result. Previous sessions appear under **Takes**.

```powershell
.\scripts\check-windows.ps1
cargo test --locked -p floe-core -p floe-dither -p floe-capture
cargo run --locked -p floe
```

### What's in this build

- Eight original scenes. Blue Hour starts with a smooth indigo gradient; halftone scenes such as Pack Ice are opt-in. The same renderer draws the preview backdrop and the exported frame. The studio keeps artwork separate from typography and controls.
- Windows captures video at 30 fps without burning in the system cursor. It records pointer movement and left-click transitions separately while recording. Export reconstructs the arrow, optionally smooths it, and animates the camera around groups of clicks. This is a stylized arrow, not a copy of every system cursor shape.
- Source video and time-stamped motion metadata are local. Styled exports are silent H.264 at 30 fps, fit within 1280 × 720, and do not intentionally upscale the source. The original remains available at its captured resolution. No microphone, system audio, webcam, window picker, global hotkey, or timeline editor in this version.
- Keyboard: **R** starts/stops, **E** exports, **P** toggles the take preview, **Left/Right** select scenes, **Tab/Shift+Tab** move focus, **Enter/Space** activate a focused button.

### Where recordings go

The default library is `Floe` under your OS video directory (fallback: `~/Videos/Floe`). Set `FLOE_LIBRARY` before launch to choose a different location. Each take lives in a fresh directory:

```
Take-…/
  source.mkv         # Original recording; on Windows it has no embedded pointer
  take.json          # Version, capture-time scene, cursor samples, clicks, duration
  capture.log        # FFmpeg diagnostics
  renders/Take-…/
    Floe.mp4         # A new file per successful export
```

Only takes with a final `take.json` appear in the library. A failed or interrupted encode can leave partial files and logs for recovery. The scene selected at export time wins over the capture-time scene.

### Other platforms

- **Linux/X11:** full X11 display via `x11grab`, with the system cursor baked in. No separate pointer motion. Use the Linux native dependency list in `.github/workflows` before building the studio.
- **WSL/Wayland:** use for engine tests or GPUI preview where a windowing and graphics backend is available. Floe does not record the Windows host desktop from WSLg. Use the Windows executable for that.
- **macOS:** an experimental AVFoundation screen-input path with the system cursor in the video, not Windows-style pointer capture. A macOS build/test job is included; it does not establish runtime support. A real Mac still needs to validate screen permission, device selection, Retina scaling and export. If FFmpeg doesn't find `Capture screen 0`, inspect `ffmpeg -f avfoundation -list_devices true -i ""`.

### Layout

| Crate | Responsibility |
| --- | --- |
| `floe` | Native application and window lifecycle |
| `floe-ui` | Studio, take library, keyboard controls and asynchronous work |
| `floe-capture` | OS input, versioned takes, real frame previews, MP4 composition |
| `floe-core` | Cursor interpolation, springs, zoom intervals, camera and presets |
| `floe-dither` | Deterministic fields, threshold matrices, palettes and rasterization |

Read [design notes](docs/DESIGN.md), [migration](docs/MIGRATION.md), and [release instructions](docs/RELEASE.md), and the [roadmap](docs/ROADMAP.md) before making this the default desktop build.
