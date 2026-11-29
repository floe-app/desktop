# Floe roadmap

## Next recording milestones

- Validate capture latency, desktop responsiveness and pointer alignment on real Windows 11 systems, including high-DPI and mixed-monitor layouts. [Windows acceptance procedure](WINDOWS-ACCEPTANCE.md).
- Evaluate Windows Graphics Capture / desktop duplication and hardware encoding against the software fallback on the same hardware and workload. Keep an escape hatch for unsupported devices.
- Next: implement Windows system audio via WASAPI loopback, separate from the microphone. Validate playback-device changes, mixed microphone/system capture and long-take synchronization.
- Add window selection, explicit audio-source selection and a reliable system-wide stop command.
- Add a real timeline with trim points and manual zoom editing. Do not display controls for operations that have not shipped.
- Improve export progress and cancellation without changing the original take.
- Verify macOS permissions and Retina capture on hardware; design a native Wayland capture path. WSLg preview is not Windows-host screen capture.
- Add code signing (Windows Authenticode, macOS notarization), an Intel macOS build and in-app updates. Installers for Linux, Windows and macOS ship since 0.3.0.

Background and dither pickers are intentionally outside the current scope.
