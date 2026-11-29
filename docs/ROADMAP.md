# Floe roadmap

## Next recording milestones

- Validate capture latency, desktop responsiveness and pointer alignment on real Windows 11 systems, including high-DPI and mixed-monitor layouts. [Windows acceptance procedure](WINDOWS-ACCEPTANCE.md).
- Evaluate Windows Graphics Capture / desktop duplication and hardware encoding against the software fallback on the same hardware and workload. Keep an escape hatch for unsupported devices.
- Add monitor/window selection, explicit audio source selection, and a reliable system-wide stop command.
- Add a real timeline with trim points and manual zoom editing. Do not display controls for operations that have not shipped.
- Improve export progress and cancellation without changing the original take.
- Verify macOS permissions and Retina capture on hardware; design a native Wayland capture path. WSLg preview is not Windows-host screen capture.
- Add Windows signing and installer/update distribution once the release path is established.

Background and dither pickers are intentionally outside the current scope.
