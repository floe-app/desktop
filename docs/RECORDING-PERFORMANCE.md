# 0.2.0 recording checks

These are developer measurements of Floe on a private Linux X11 desktop, **not** Windows measurements. None of the input was a user's desktop. The workload and what each metric excludes matter more than a single speedup.

## During a recording

With the Floe window visible on a stationary 1280 × 800 Xvfb desktop, sample the Floe process's user+system CPU time for five seconds beginning two seconds after pressing Record. Three runs of each development build; the same pinned Rust toolchain, FFmpeg and virtual desktop. The harness (`scripts/bench-studio-x11.py`, kept in the [v0.2.0 tree](https://github.com/floe-app/desktop/tree/v0.2.0/scripts)) creates a private X server, records, stops and checks there is a finalized take. Medians, expressed as a percentage of one logical core: **26.6% in the alpha; 2.6% in the candidate** (raw alpha 26.6, 26.2, 27.2; candidate 2.6, 2.6, 2.8). This excludes the FFmpeg process and the X server. It is a measurement of studio overhead while visible, not a measure of whole-machine CPU or mouse responsiveness. The app now caches the desk during capture and updates the separate clock only when its displayed second changes.

## Recorder worker and FFmpeg

The capture benchmark (`scripts/bench-capture.py` in the [v0.2.0 tree](https://github.com/floe-app/desktop/tree/v0.2.0/scripts)) ran at 1920x1080 and then 2560x1440. The harness uses a moving 640 × 360 test pattern at 30 fps on a private Xvfb, calls the real Rust Recording API and holds for two seconds **after readiness**. It reports start request to Recording, stop request to Saved, and process CPU (driver plus reaped subprocesses, including FFmpeg and FFprobe; excludes the X server, pattern generator, build and validation). CPU is divided by each take's **actual** media duration. Clip lengths differ because the hold starts after each version's readiness report. Three runs per case, medians, Debian 13 x86-64, FFmpeg 7.1.5, 8 logical CPUs on a virtual Intel Xeon at 2.50 GHz. No special warm-up or CPU pinning.

| Desktop | Alpha / candidate source | Start to Recording | Stop to Saved | CPU seconds per media second |
| --- | --- | --- | --- | --- |
| 1920 × 1080 | Both 1920 × 1080 | 328 → 165 ms | 255 → 122 ms | 0.69 → 0.62 |
| 2560 × 1440 | 2560 × 1440 / 1920 × 1080 | 352 → 170 ms | 320 → 128 ms | 1.18 → 0.76 |

The second row includes the benefit of fewer encoded pixels. A separate opt-out smoke run retained 2560 × 1440; it is not a timing comparison. All runs decoded at approximately 30 frames per media second. Time to Recording is *reported readiness*, not the latency between a physical input and its appearance in a file. FFmpeg's duplicate/drop counters reflect its output synchronization, not samples never delivered by a capture driver.

## Windows acceptance remains separate

Compare an actual Windows 11 capture with the same display layout and FFmpeg build, preferably on the computer that showed the lag. If you prefer source detail over encoder load, run a second comparison with `FLOE_CAPTURE_NATIVE=1`. Inspect source before export, and test pointer alignment at the edges of every display. [Procedure](WINDOWS-ACCEPTANCE.md).
