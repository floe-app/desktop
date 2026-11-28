# Designing the Floe studio

## One command stays in reach

**Start recording** is the primary action. It lives in the top bar, not at the bottom of a scrolling settings form. The same spot becomes **Cancel start**, **Stop recording** with an elapsed clock, then **Saving take…**. The clock starts when the capture backend reports frames, not when a button was pressed. The window does not dismiss an active save or export just because the user closes it.

**Studio** and **Takes** are two views of the same session. Selecting a saved take chooses the source for both preview and export. The inspector names that take and the current scene. Export writes a new MP4 rather than changing the source. **Show source** and **Show export** reveal actual files; they are not playback controls. During capture or export, scene changes and take selection are locked to avoid changing the meaning of an in-flight command. In a preview-only session the record command is unavailable, not a simulated recording.

## A sample is not a screen capture

The monitor initially displays a **Framing guide**: a 16:9 sample with an original vector drawing of stacked ice. The matte uses the scene's inset and corner radius so that choosing **Bare** actually takes it to the edge. Its illustration and scene title are studio guides; neither is composited into a recording. The guide is not a live view of the desktop. The default **Blue Hour** scene is a smooth blue gradient. **Pack Ice** and other textured looks remain available in the scene collection.

**Preview take** replaces the *whole* guide with one real decoded frame, using the take's aspect ratio and the current scene, camera and cursor treatment. The monitor switches to **Recorded frame** and reports the sampled time. The command becomes **Show guide**. Changing the source, scene or pointer treatment invalidates that frame. There is no scrubber, playback timeline or pretend transport. See [the monitor](../crates/floe-ui/src/stage.rs) and [the still-frame renderer](../crates/floe-capture/src/export/preview.rs).

## Surface, type and layout

- Use ink-charcoal for the workspace, slightly lifted neutral panels for groups, and a recessed matte for the monitor. Glacial mint identifies the primary command and selections; coral distinguishes an active recording or failure. Scene texture belongs in the artwork and thumbnails, never underneath application labels.
- Use Segoe UI on Windows, the system UI font on macOS, and installed Inter or the system UI font on Linux. Section titles, body copy and compact metadata have explicit pixel sizes and line heights. Monospaced numerals are reserved for timing, identifiers and small indices. No font download or symbol font is required: the logo, illustration and small utility icons are GPUI paths.
- Wide windows pair the monitor with a bounded inspector. Below 856 logical pixels the inspector moves below the workspace. Thumbnails wrap into balanced rows. Short windows scroll the workspace between a fixed command bar and status strip. Very wide windows keep a centered working area rather than stretching controls to the edges. [Layout rules and tests](../crates/floe-ui/src/layout.rs).
- Selection is not color alone: the scene gets a check, the tab an underline, and the selected take a text label. Working commands have hover, keyboard focus and tab stops; unavailable commands do not receive clicks or keyboard focus. Shortcuts are local to the studio: **R** record/stop, **P** preview/guide, **E** export, **←/→** change scene, **Tab/Shift+Tab** move focus. Windows exposes pointer switches; other backends describe the embedded cursor instead of offering inert settings.

## Rendering boundaries

GPUI is pinned to [`gpui-pre` 0.3.14](https://crates.io/crates/gpui-pre) and its [matching platform crate](https://crates.io/crates/gpui-pre-platform). The current controls use the existing GPUI dependency. [GPUI Kit’s component catalog](https://gpui-kit.com/component) is a reference for future controls such as dialogs and resizable panes; the studio does not import a second widget library just to render buttons. The guide reuses a fixed-aspect backdrop across window resizes; thumbnail images are built once. Capture runs on its own worker. Still decoding and MP4 export are dispatched off the UI thread. Only an active recording polls capture state.

The scene rasterizer is [floe-dither](../crates/floe-dither/src/render.rs), not a UI noise filter. It samples a field on a cell grid and compares the fractional distance between palette stops to a threshold. The [matrix](../crates/floe-dither/src/matrix.rs) supplies the ranks. The recording canvas keeps that backdrop fixed; the camera moves the foreground. For the threshold technique, see [Ordered dithering with a fragment shader](https://gradients.sh/blog/ordered-dithering-shader).
