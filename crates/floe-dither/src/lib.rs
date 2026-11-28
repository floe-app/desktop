//! # floe-dither
//!
//! A small ordered-dithering engine shared by the UI (backdrops, meters,
//! thumbnails) and, later, the export pipeline (scene backgrounds).
//!
//! The model is the classic "tone → dots" pipeline:
//!
//! 1. A [`Field`] produces a *tone* between `0.0` (paper) and `1.0` (ink) for
//!    every cell of the output.
//! 2. A threshold [`Matrix`] gives every cell of a small repeating tile its own
//!    threshold. Neighbouring cells round in different directions, so a patch
//!    of cells averages out to the tone it should have been.
//! 3. A [`Palette`] maps the result to colours. We use *palette dithering*:
//!    the threshold picks between the two palette stops a tone falls between,
//!    so only brand colours ever reach the screen.
//!
//! Three rules keep the result crisp (they are the usual failure modes):
//!
//! * **Sample once per cell.** Every device pixel inside a cell gets the same
//!   colour, otherwise cells grow soft edges.
//! * **Dither last, in output colour space.** Palette stops are plain sRGB
//!   bytes; nothing is blended after quantisation.
//! * **Never resample.** Callers must render at the exact device-pixel size of
//!   the target and draw the buffer 1:1. Scaling a dither turns it into mush.

mod color;
mod field;
mod image;
mod matrix;
mod render;

pub use color::{Palette, Rgba8};
pub use field::Field;
pub use image::dither_luma;
pub use matrix::Matrix;
pub use render::{DitherSpec, PixelFormat, render, render_into};
