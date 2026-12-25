# Architecture

This page explains how a recording becomes an exported video, and lists the rules the code relies on. Read it before changing capture, export or the take format.

## Crates

```text
floe (binary)
└── floe-ui          studio window (GPUI)
    ├── floe-capture capture, takes, settings, FFmpeg, export
    │   └── floe-core
    └── floe-core    cursor smoothing, auto-zoom, camera, scenes
```

- **`floe-core`** has no UI or platform code. It turns a pointer track into a smoothed cursor path, clicks into zoom segments, and both into a camera position for every frame. It is tested on its own.
- **`floe-capture`** runs FFmpeg to record and export, owns the `.floe` project folder, take document and user settings, and samples the pointer and picks the monitor and encoder.
- **`floe-ui`** is the studio: open one project, record and stop, edit, preview and export. Project selection, settings reads, file moves, decoding and encoding run off the UI thread.

## Requirements

Recording needs a session Floe can capture, and everything that reads a take needs FFmpeg. `crates/floe-capture/src/requirements.rs` checks both before first use: the session from its environment (a Wayland session, WSL or a missing X11 display rules recording out on Linux), and FFmpeg by starting `ffmpeg` and `ffprobe` and reading FFmpeg's encoder and device lists for `libx264` and the platform's screen input. Each problem says what it stops (recording; recording and export; or everything), what still works and what to do. The studio disables what a problem stops and explains it in the frame area while no take is open, or while no take can be read at all; FFmpeg is checked again on request. When the window itself cannot open, as without a working graphics driver or outside a desktop session, `crates/floe/src/cannot_start.rs` shows why in a system dialog and Floe exits.

## Recording

1. Floe reserves a new project directory, `Floe YYYY-MM-DD HH.MM.SS.floe`, in the configured folder. The time is local. A numeric suffix before `.floe` distinguishes colliding names.
2. FFmpeg captures the screen into `source.mkv`:
   - Windows: Desktop Duplication (`ddagrab`) or GDI (`gdigrab`), encoded with a hardware encoder when one works, otherwise `libx264`. The pointer is not drawn into the video.
   - Linux: `x11grab`, with XCB pointer positions in root pixels.
   - macOS (experimental): `avfoundation`, with the display index from `CGGetActiveDisplayList` and pointer positions in Quartz points.
3. Each capture attempt samples primary clicks and pointer motion relative to the selected display. On macOS and X11, if tracking cannot start, FFmpeg draws the native cursor and the pointer track stays empty.
4. On stop, FFmpeg finalizes the file. The pointer track is trimmed to the recorded media interval and `take.json` is written. The studio opens the saved project directly once the metadata has been published.

Auto probes available hardware encoders before recording. If hardware capture fails in its first 5 seconds, Floe retries once with `libx264` on the same display, using `gdigrab` on Windows. The file from the failed attempt is kept as `source-attempt-1.mkv`.

A stop before the studio shows the recording as started cancels it: nothing is saved, and the take folder goes again when it holds only `capture.log` and `source.mkv`. A folder with anything else, such as `source-attempt-1.mkv`, is kept for diagnosis.

## Project folder

A [`.floe` project](PROJECTS.md) is a directory containing one take. The studio opens it from the folder picker without changing the default recording destination. At startup it looks for the latest complete recording in that destination by the modification time of `source.mkv`. It probes only the selected source, not every recording in the folder.

```text
Floe 2026-12-25 21.24.00.floe/
├── source.mkv        captured screen
├── capture.log       capture diagnostics
├── take.json         version, scene, pointer track, duration, frame rate
└── renders/Take-…/   one folder per export
    ├── decode.log
    ├── render.log
    ├── export.json   plan, scene and Floe version the export was made from
    └── Floe.mp4
```

The folder name is not a schema version. `crates/floe-capture/src/project.rs` handles naming, discovery and moving a confirmed recording to a recoverable `Floe Trash` folder. A move takes the original, edits and every export together. The studio retains its current selection on a cancelled or failed open or move.

`take.json` is version 1 and is defined in `crates/floe-capture/src/take.rs`. Extensionless `Take-<unix millis>-<n>` folders open without a rename or migration. Version-1 takes from older releases, including ones with dither backgrounds, must keep loading and exporting. `crates/floe-capture/tests/upgrade_take.rs` covers the old format. `project.rs` tests folder moves and compatibility, and `tests/playback.rs` exercises playback and export from `.floe` paths.

## Export

Export streams frames through three stages. Nothing is buffered per take.

```text
source.mkv ──ffmpeg decode──▶ RGBA frames ──compose (Rust)──▶ RGBA frames ──ffmpeg libx264──▶ Floe.mp4
```

1. **Probe.** `ffprobe` reads the source size, duration and audio streams. The export options (size, frame rate and quality, kept in the settings) become the plan for this take: the size fitted to the source and never upscaled, the frame rate the take's own or a lower one.
2. **Plan.** `floe-core` builds the smoothed cursor path, the zoom segments from the clicks and the camera path, sampled at the take's frame rate whatever the export's, so motion matches the studio.
3. **Decode.** FFmpeg decodes `source.mkv` to raw RGBA at the export's frame rate: at the output size, or up to the zoom scale larger (never larger than the source) so zoomed frames show real source detail.
4. **Compose.** For each frame, `FrameLayout::compose_frame` in `floe-capture/src/export.rs` draws the scene background, resamples the camera's viewport of the source with a Catmull-Rom filter, then draws click rings and the pointer. A frame with no zoom and no scene framing is copied as is.
5. **Encode.** FFmpeg encodes H.264 (`yuv420p`) and re-encodes the microphone track from the source as AAC.
6. **Publish.** The export is written as `render.partial.mp4` and renamed to `Floe.mp4` only after the decoded frame count matches the source duration. `export.json` is written first, so every published file has one.

GIF export streams the same decode and composition twice. First, `palettegen` builds a global palette from changed pixels and writes one 16×16 BGRA frame in the job folder. Then `paletteuse` reads that palette from the start, so FFmpeg does not queue the video waiting for the palette. Progress counts both passes, each pass checks its own frame count, and the temporary palette is removed on success, failure or cancellation.

The still and playback in the studio use the same `compose_frame` step, so they show what export writes.

Before an export starts, the export dialog looks for a render folder whose `export.json` has the take's current scene, the same plan and this Floe version, and whose file is still there. When it finds one, it shows that file instead of making it again. Exports made before Floe kept this record have no `export.json` and never match.

### Camera

Zoom segments come from clicks: each click starts a segment 0.45 s before it and holds 1.6 s after it, and a segment that would start 1.2 s or less after the previous one ends extends it instead. Clicks up to 3.25 s apart share one zoom. While a segment is active, the camera targets 2× magnification and follows the pointer with a dead zone. Three critically damped springs (centre x, centre y and scale) move the camera towards its target, so motion stays continuous when the target changes. A spring that is within 1e-5 of its target and nearly still is set exactly to the target. This lets the camera return to rest after a zoom.

## FFmpeg

Floe looks for `ffmpeg` and `ffprobe` in this order: `FLOE_FFMPEG_DIR`, the folder of the Floe executable (Windows, macOS app bundle), `../lib/floe` next to it (Linux packages), then `PATH`. `scripts/ffmpeg.sh` produces the pinned build that the packages and CI use.

## Rules the code relies on

- `source.mkv` is never written after a take is saved, and `take.json` changes only through `save_scene`, which replaces the scene atomically and keeps every other field. Each export goes to a new `renders/Take-…/` folder and leaves `export.json` beside its file.
- Version-1 takes, including dither backgrounds, keep loading and exporting. Their pickers stay removed from the UI.
- Decoding, export and capture control run off the UI thread.
- Every shortcut the app advertises works. An unavailable feature is disabled with its reason, not shown as working.
- Colours and sizes come only from the tokens in `crates/floe-ui/src/design.rs`. Remove a token together with its last use. The contrast tests there must pass.
- Windows capture never silently records a different display. A hardware path that fails in its first 5 seconds falls back once to `gdigrab` and `libx264`.
- `capture.log` keys and the take file formats stay stable. Cover format changes with tests.
