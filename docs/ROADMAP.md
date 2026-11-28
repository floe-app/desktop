# Roadmap

Status: alpha. Windows is the first target. Everything below is open unless it says otherwise.

## Verify what exists
- [ ] Run `cargo test --workspace` and `cargo build --release -p floe` on Windows and fix failures
- [ ] Make CI green on `windows-2025` and Linux
- [ ] Test real screen capture on Windows
- [ ] Test audio capture
- [ ] Test auto-zoom on real recordings and tune the camera spring and smoothing

## Recording
- [ ] Screen and window picker
- [ ] Cursor hide/show and click effects
- [ ] Global hotkeys and system tray for start/stop
- [ ] Replace the FFmpeg dependency with a built-in encoder, or bundle FFmpeg with the release

## Editing and export
- [ ] Timeline editor: trim, and edit zoom regions by hand
- [ ] Scene presets: select, save, share
- [ ] Backgrounds, padding, rounded corners, shadows in the exported video
- [ ] Export presets (resolution, fps, MP4, GIF) with a progress bar

## UI
- [ ] Dither style picker with live preview
- [ ] Settings screen
- [ ] Evaluate gpui-kit components where they help, without replacing the custom design

## Platforms
- [ ] Linux capture backend (X11 and Wayland)
- [ ] macOS capture backend (needs a Mac or a macOS CI runner to test)

## Distribution
- [ ] Windows installer (MSI or NSIS) and code signing
- [ ] Auto-update
- [ ] Logs, crash reporting and opt-in telemetry
- [ ] Confirm the project license, then publish the first tagged prerelease
