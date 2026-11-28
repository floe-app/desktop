//! Rasterising a [`DitherSpec`] into a pixel buffer.

use std::hash::{DefaultHasher, Hash, Hasher};

use serde::{Deserialize, Serialize};

use crate::{Field, Matrix, Palette, Rgba8};

/// Byte order of the produced buffer. Both are 8 bits per channel, straight
/// alpha, 4 bytes per pixel, rows top to bottom.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum PixelFormat {
    /// `R, G, B, A`: what image encoders expect.
    Rgba8,
    /// `B, G, R, A`: what GPUI's sprite atlas expects.
    Bgra8,
}

impl PixelFormat {
    #[inline]
    pub(crate) fn encode(self, color: Rgba8) -> [u8; 4] {
        match self {
            PixelFormat::Rgba8 => [color.r, color.g, color.b, color.a],
            PixelFormat::Bgra8 => [color.b, color.g, color.r, color.a],
        }
    }
}

/// Everything needed to draw one dithered surface.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DitherSpec {
    /// Where the ink goes.
    pub field: Field,
    /// Optional second field multiplied into the first, e.g. a ramp that
    /// fades a texture out towards one edge.
    #[serde(default)]
    pub mask: Option<Field>,
    /// How ink is spread across neighbouring cells.
    #[serde(default)]
    pub matrix: Matrix,
    /// Edge length of one dither cell in **device** pixels (at least 1).
    #[serde(default = "default_cell")]
    pub cell: u32,
    /// Paper → ink colours.
    pub palette: Palette,
    /// Contrast around mid-grey applied to the tone before dithering.
    #[serde(default = "default_gain")]
    pub gain: f32,
    /// Added to the tone after `gain`; lifts or darkens the whole surface.
    #[serde(default)]
    pub bias: f32,
}

fn default_cell() -> u32 {
    3
}

fn default_gain() -> f32 {
    1.0
}

impl DitherSpec {
    pub fn new(field: Field, palette: Palette) -> Self {
        DitherSpec {
            field,
            mask: None,
            matrix: Matrix::default(),
            cell: default_cell(),
            palette,
            gain: 1.0,
            bias: 0.0,
        }
    }

    pub fn matrix(mut self, matrix: Matrix) -> Self {
        self.matrix = matrix;
        self
    }

    pub fn cell(mut self, cell: u32) -> Self {
        self.cell = cell.max(1);
        self
    }

    pub fn mask(mut self, mask: Field) -> Self {
        self.mask = Some(mask);
        self
    }

    pub fn gain(mut self, gain: f32) -> Self {
        self.gain = gain;
        self
    }

    pub fn bias(mut self, bias: f32) -> Self {
        self.bias = bias;
        self
    }

    /// Whether the picture changes over time.
    pub fn is_animated(&self) -> bool {
        self.field.is_animated() || self.mask.is_some_and(|mask| mask.is_animated())
    }

    /// A stable-within-a-process identity for caching rendered buffers.
    ///
    /// The spec contains floats, which are not `Hash`; hashing the debug
    /// representation is simple, collision-safe enough for a cache key and
    /// far cheaper than rendering.
    pub fn fingerprint(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        format!("{self:?}").hash(&mut hasher);
        hasher.finish()
    }

    /// Final tone of the cell centred at (`u`, `v`).
    #[inline]
    fn tone(&self, u: f32, v: f32, aspect: f32, time: f32) -> f32 {
        let mut tone = self.field.tone(u, v, aspect, time);
        if let Some(mask) = &self.mask {
            tone *= mask.tone(u, v, aspect, time);
        }
        (tone - 0.5) * self.gain + 0.5 + self.bias
    }
}

/// Renders `spec` into a new `width × height` buffer.
pub fn render(
    spec: &DitherSpec,
    width: u32,
    height: u32,
    time: f32,
    format: PixelFormat,
) -> Vec<u8> {
    let mut pixels = vec![0u8; width as usize * height as usize * 4];
    render_into(spec, width, height, time, format, &mut pixels);
    pixels
}

/// Renders `spec` into an existing buffer of exactly `width * height * 4`
/// bytes, so animated surfaces can reuse their allocation.
///
/// # Panics
/// Panics if `out` has the wrong length.
pub fn render_into(
    spec: &DitherSpec,
    width: u32,
    height: u32,
    time: f32,
    format: PixelFormat,
    out: &mut [u8],
) {
    let (width, height) = (width as usize, height as usize);
    assert_eq!(
        out.len(),
        width * height * 4,
        "buffer does not match the requested size"
    );
    if width == 0 || height == 0 {
        return;
    }

    let cell = spec.cell.max(1) as usize;
    let columns = width.div_ceil(cell);
    let rows = height.div_ceil(cell);
    let aspect = width as f32 / height as f32;
    let row_bytes = width * 4;

    // One row of cells is resolved to colours first, then stamped out as
    // `cell` identical pixel rows. Tone is sampled at the cell centre so each
    // cell is a single flat colour.
    let mut line = vec![0u8; row_bytes];
    for row in 0..rows {
        let v = ((row as f32 + 0.5) * cell as f32 / height as f32).min(1.0);
        for column in 0..columns {
            let u = ((column as f32 + 0.5) * cell as f32 / width as f32).min(1.0);
            let tone = spec.tone(u, v, aspect, time);
            let threshold = spec.matrix.threshold(column as u32, row as u32);
            let color = format.encode(spec.palette.pick(tone, threshold));

            let start = column * cell;
            let end = (start + cell).min(width);
            for pixel in line[start * 4..end * 4].as_chunks_mut::<4>().0 {
                pixel.copy_from_slice(&color);
            }
        }

        let first = row * cell;
        let last = (first + cell).min(height);
        for y in first..last {
            out[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(&line);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> DitherSpec {
        DitherSpec::new(
            Field::Linear { angle: 0.0 },
            Palette::duotone(Rgba8::rgb(0x0b0d10), Rgba8::rgb(0xe9f1f5)),
        )
    }

    #[test]
    fn output_contains_only_palette_colours() {
        let spec = spec().cell(2);
        let pixels = render(&spec, 64, 32, 0.0, PixelFormat::Rgba8);
        assert_eq!(pixels.len(), 64 * 32 * 4);
        for pixel in pixels.as_chunks::<4>().0 {
            let color = Rgba8 {
                r: pixel[0],
                g: pixel[1],
                b: pixel[2],
                a: pixel[3],
            };
            assert!(spec.palette.stops().contains(&color));
        }
    }

    #[test]
    fn a_ramp_gets_denser_towards_the_ink_side() {
        let spec = spec().cell(1);
        let (w, h) = (128, 16);
        let pixels = render(&spec, w, h, 0.0, PixelFormat::Rgba8);
        let ink = spec.palette.ink();
        let inked = |from: u32, to: u32| {
            (0..h)
                .flat_map(|y| (from..to).map(move |x| (x, y)))
                .filter(|&(x, y)| pixels[((y * w + x) * 4) as usize] == ink.r)
                .count()
        };
        let (left, middle, right) = (inked(0, 32), inked(48, 80), inked(96, 128));
        assert!(left < middle && middle < right, "{left} {middle} {right}");
    }

    #[test]
    fn cells_are_flat_blocks() {
        // With 4px cells every 4×4 block must be a single colour.
        let pixels = render(&spec().cell(4), 32, 32, 0.0, PixelFormat::Rgba8);
        for block_y in 0..8 {
            for block_x in 0..8 {
                let at = |x: usize, y: usize| &pixels[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4];
                let first = at(block_x * 4, block_y * 4);
                for y in 0..4 {
                    for x in 0..4 {
                        assert_eq!(at(block_x * 4 + x, block_y * 4 + y), first);
                    }
                }
            }
        }
    }

    #[test]
    fn bgra_swaps_red_and_blue() {
        let flat = DitherSpec::new(
            Field::Flat { tone: 1.0 },
            Palette::duotone(Rgba8::rgb(0x000000), Rgba8::rgb(0x112233)),
        );
        assert_eq!(
            render(&flat, 1, 1, 0.0, PixelFormat::Rgba8),
            [0x11, 0x22, 0x33, 0xff]
        );
        assert_eq!(
            render(&flat, 1, 1, 0.0, PixelFormat::Bgra8),
            [0x33, 0x22, 0x11, 0xff]
        );
    }

    #[test]
    fn odd_sizes_do_not_overflow_the_buffer() {
        for (w, h) in [(1, 1), (7, 5), (33, 17), (0, 9)] {
            let pixels = render(&spec().cell(4), w, h, 1.0, PixelFormat::Bgra8);
            assert_eq!(pixels.len(), (w * h * 4) as usize);
        }
    }

    #[test]
    fn fingerprint_tracks_the_spec() {
        assert_eq!(spec().fingerprint(), spec().fingerprint());
        assert_ne!(spec().fingerprint(), spec().cell(5).fingerprint());
        assert_ne!(spec().fingerprint(), spec().bias(0.1).fingerprint());
    }

    #[test]
    fn spec_round_trips_through_json() {
        let spec = spec()
            .mask(Field::Linear { angle: 90.0 })
            .matrix(Matrix::Bayer8);
        let json = serde_json::to_string(&spec).unwrap();
        assert_eq!(serde_json::from_str::<DitherSpec>(&json).unwrap(), spec);
    }
}
