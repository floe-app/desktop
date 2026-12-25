# AGENTS.md: floe-ui

The studio. Read [docs/DESIGN.md](../../docs/DESIGN.md) before any change here, and
the root [AGENTS.md](../../AGENTS.md) for checks and boundaries.

## Map

| File | Holds |
| :-- | :-- |
| `design.rs` | Every colour (`Tone`), space, size and radius. No literal colours or sizes elsewhere. |
| `ui.rs`, `components/` | Shared pieces: text styles, rows, Floe's own controls (buttons, sliders, switches, swatches, segmented choices), the rail, the toolbar, inspector sections |
| `lib.rs` | `Studio` state, the window layout, keys, toasts |
| `layout.rs` | Start, capture and editor screens; window minimum size |
| `start.rs` | Launch actions and capture details when no project is open |
| `stage.rs` | The frame, loading and retry, capture hint and export button |
| `export_panel.rs` | The export dialog: format, size, frame rate and quality of the next export |
| `timeline.rs`, `playhead.rs`, `player.rs` | Transport, ruler, clip and zoom lanes, trimming, playback |
| `project.rs` | Project picker, title, active recording, folder moves and confirmation |
| `inspector.rs`, `look.rs` | The look: background, frame, cursor, zoom; the inspector's pages and their tabs in the rail |
| `review.rs`, `still.rs` | Reading stills off the UI thread |
| `requirements.rs` | What the system lacks (session, FFmpeg), the controls it disables and its explanation in the frame area |

## Rules

- Nothing decodes, encodes or touches the disk on the UI thread. Use
  `cx.background_executor()` and update the entity when the work lands.
- Sizes come from `design.rs` on the 2/4/8/12/16 spacing scale. A fixed-height
  region (`size::TIMELINE`, `size::TOP_BAR`) is defined as the sum of its parts.
- Measure, don't mirror: the frame well and the timeline report their laid-out
  bounds through a `gpui::canvas` probe. Never recompute a region's size from window
  size and constants elsewhere.
- Images are drawn one image pixel per screen pixel: read them at the target size in
  physical pixels (`window.scale_factor()`) and size the element by pixels divided
  by scale. GPU scaling, even by a percent, softens text.
- Every interactive control has an accessible role and label; shortcuts appear in
  its tooltip through `ui::tooltip` and `ui::keycap`.
- Return GPU images you replace with `cx.drop_image`.
- UI code compiles only with GPUI. If you cannot build it, keep changes small,
  reason about every API you call against the GPUI sources, and rely on CI.
