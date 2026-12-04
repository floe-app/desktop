# Roadmap

What we plan to work on next, roughly in order. Plans change; the [issues](https://github.com/floe-app/desktop/issues) have the current status. If you want to work on one of these, comment on the related issue or open one first.

## Recording

- Measure capture latency, desktop responsiveness and pointer alignment on real Windows 11 machines, including high-DPI and mixed-monitor setups ([Windows acceptance](WINDOWS-ACCEPTANCE.md)).
- Compare Windows Graphics Capture, Desktop Duplication and hardware encoding with the software path on the same hardware, and keep a fallback for unsupported devices.
- System audio on Windows through WASAPI loopback, separate from the microphone, including device changes and sync on long recordings.
- Recording a single window, choosing the audio source, and a system-wide stop shortcut.
- Native Wayland capture, and verified macOS permissions and Retina capture.

## Editing and export

- Trimming on the timeline.
- Editing zooms on the timeline: moving, resizing, adding and removing them.
- Square (1:1) and vertical (9:16) formats from the same take, with zooms aimed for each.
- Motion blur for fast cursor and camera moves.
- Masks that hide private data, such as keys and email addresses, after recording.
- GIF export.
- A webcam overlay.

## Distribution

- Code signing: Windows Authenticode and macOS notarization.
- An Intel macOS build.
- In-app updates.
