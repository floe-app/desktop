//! Dithering existing pictures (recording posters, thumbnails).

use crate::{Matrix, Palette, PixelFormat};

/// Converts an RGBA picture into a palette dither of its luminance.
///
/// The source is scaled to *cover* the `width × height` target (centre crop),
/// sampled once per cell, and each cell is inked from `palette` according to
/// its brightness. Thumbnails rendered this way share one visual language no
/// matter what was recorded.
///
/// `source` must hold `source_width * source_height * 4` RGBA bytes; the
/// function returns an empty-ink buffer if it does not.
pub fn dither_luma(
    source: &[u8],
    source_width: u32,
    source_height: u32,
    width: u32,
    height: u32,
    cell: u32,
    matrix: Matrix,
    palette: &Palette,
    format: PixelFormat,
) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    let mut out = vec![0u8; width * height * 4];
    if width == 0 || height == 0 {
        return out;
    }

    let (sw, sh) = (source_width as usize, source_height as usize);
    let source_ok = sw > 0 && sh > 0 && source.len() == sw * sh * 4;

    // "Cover" fit: scale by the larger ratio and centre the overflow.
    let scale = if source_ok {
        (width as f32 / sw as f32).max(height as f32 / sh as f32)
    } else {
        1.0
    };
    let offset_x = (sw as f32 - width as f32 / scale) * 0.5;
    let offset_y = (sh as f32 - height as f32 / scale) * 0.5;

    // Rec. 709 luma of the source pixel nearest to a target position.
    let luma_at = |x: f32, y: f32| -> f32 {
        if !source_ok {
            return 0.0;
        }
        let sx = ((offset_x + x / scale) as usize).min(sw - 1);
        let sy = ((offset_y + y / scale) as usize).min(sh - 1);
        let p = &source[(sy * sw + sx) * 4..(sy * sw + sx) * 4 + 4];
        (0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32) / 255.0
    };

    let cell = cell.max(1) as usize;
    let quarter = cell as f32 * 0.25;
    for row in 0..height.div_ceil(cell) {
        for column in 0..width.div_ceil(cell) {
            // Average four taps inside the cell: cheap anti-aliasing that
            // stops thin source details from flickering in and out.
            let (cx, cy) = ((column * cell) as f32, (row * cell) as f32);
            let tone = (luma_at(cx + quarter, cy + quarter)
                + luma_at(cx + 3.0 * quarter, cy + quarter)
                + luma_at(cx + quarter, cy + 3.0 * quarter)
                + luma_at(cx + 3.0 * quarter, cy + 3.0 * quarter))
                * 0.25;
            let threshold = matrix.threshold(column as u32, row as u32);
            let color = format.encode(palette.pick(tone, threshold));

            for y in row * cell..((row + 1) * cell).min(height) {
                for x in column * cell..((column + 1) * cell).min(width) {
                    out[(y * width + x) * 4..(y * width + x) * 4 + 4].copy_from_slice(&color);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rgba8;

    #[test]
    fn white_inks_everything_and_black_inks_nothing() {
        let palette = Palette::duotone(Rgba8::rgb(0x000000), Rgba8::rgb(0xffffff));
        let white = vec![255u8; 8 * 8 * 4];
        let out = dither_luma(
            &white,
            8,
            8,
            16,
            16,
            2,
            Matrix::Bayer4,
            &palette,
            PixelFormat::Rgba8,
        );
        assert!(
            out.as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [255, 255, 255, 255])
        );

        let mut black = vec![0u8; 8 * 8 * 4];
        black
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .for_each(|p| p[3] = 255);
        let out = dither_luma(
            &black,
            8,
            8,
            16,
            16,
            2,
            Matrix::Bayer4,
            &palette,
            PixelFormat::Rgba8,
        );
        assert!(out.as_chunks::<4>().0.iter().all(|p| *p == [0, 0, 0, 255]));
    }

    #[test]
    fn a_bad_source_buffer_is_handled_gracefully() {
        let palette = Palette::duotone(Rgba8::rgb(0x101010), Rgba8::rgb(0xffffff));
        let out = dither_luma(
            &[1, 2, 3],
            8,
            8,
            4,
            4,
            1,
            Matrix::Bayer2,
            &palette,
            PixelFormat::Rgba8,
        );
        assert!(
            out.as_chunks::<4>()
                .0
                .iter()
                .all(|p| *p == [0x10, 0x10, 0x10, 0xff])
        );
    }
}
