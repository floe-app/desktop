# AGENTS.md: floe-capture

Capture, the take format, export, preview, playback and thumbnails. Read
[docs/ARCHITECTURE.md](../../docs/ARCHITECTURE.md) first, and the root
[AGENTS.md](../../AGENTS.md) for checks and boundaries.

## Map

| Path | Holds |
| :-- | :-- |
| `project.rs` | `.floe` naming, discovery, opening and recoverable moves; see [Projects](../../docs/PROJECTS.md) |
| `take.rs` | The version-1 `take.json` document and atomic scene save |
| `recording.rs`, `capture_command.rs`, `monitor.rs`, `windows_*.rs` | Live recording and pointer sampling |
| `export.rs`, `export/render.rs` | Export: plan, decode, compose (`FrameLayout`, `Motion`), encode, publish |
| `export/options.rs` | Export options (format, size, frame rate, quality), the plan they give a take, and the record each export leaves |
| `export/preview.rs` | One composed still, and the raw thumbnail |
| `export/playback.rs` | Streaming composed frames for the studio |
| `export/yuv.rs` | RGBA to BT.709 4:2:0 conversion |
| `tools.rs` | Finding and running `ffmpeg`/`ffprobe` |
| `requirements.rs` | What recording, review and export need from the session and FFmpeg, and how each problem is explained |

## Rules

- Export publishes atomically: write `render.partial.mp4`, check the decoded frame
  count against the expected one, then rename. A failed or cancelled export leaves
  the source and the last export untouched.
- Preview, playback and export share `FrameLayout`, `Motion` and `decode_size`.
  A change to how a frame looks belongs there, once.
- A trimmed take is cut only at export time (`-ss`/`-t` on the inputs), and the
  camera is still planned over the whole take.
- FFmpeg processes are owned by `Process`, which kills them on drop; never leave a
  child running when a function returns early.
- Tests that need FFmpeg generate a short `testsrc` take; keep them under a second
  of media and give each scratch folder a unique name.
