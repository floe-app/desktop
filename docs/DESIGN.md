# Scene and interface decisions

## Artwork, not wallpaper

The starting scene is **Pack Ice**. Its dark floes and glacial cyan are deliberately more graphic than the surrounding panel. **Paper** frames technical demos with a lighter ink; **Bare** removes padding, corners and shadows instead of changing the content. Dither never covers recorded text, pointer pixels, or UI labels. The “Backdrop preview” label distinguishes scene art from a captured image. “Preview take” shows a real decoded still, not an imitation of a live display.

## Ordered dithering

The implementation is in `floe-dither`, not a CSS or canvas effect. Sample a scalar field once at the center of a device-pixel cell. Compare the fractional position between two palette stops to `(rank + 0.5) / tile_area` from a fixed threshold tile. In a flat quarter-tone, precisely 4 of 16 cells use the higher stop of a 4×4 Bayer tile. The tests check this relationship, palette-only output, byte order and non-multiple canvas sizes. The field and grid stay fixed in the recording canvas when the camera zooms; the separate foreground moves instead. See [the Bayer threshold and shader explanation](https://gradients.sh/blog/ordered-dithering-shader).

## Native shell

GPUI is pinned as [`gpui-pre` 0.3.14](https://crates.io/crates/gpui-pre) and its [matching platform crate](https://crates.io/crates/gpui-pre-platform), the packaged snapshot of Zed `f126950`. The window uses `gpui_platform::application()`; see [upstream GPUI](https://github.com/zed-industries/zed/blob/main/crates/gpui/README.md). Our controls are native GPUI elements with a small shared style module, not an embedded website. [GPUI Kit](https://gpui-kit.com/) is a candidate for heavier widgets later; we do not ship its stock visual system or add a second GPUI dependency for these few controls.

Keep the foreground thread for input and view state. The stage reuses its backdrop for identical size, scene and scale. Source capture and video export run separately. The frame preview uses the same frame layout, cursor and camera logic as the export; it is deliberately a single still, not an editor playback promise.
