//! Threshold matrices.
//!
//! A threshold matrix answers one question: "given this cell's position, how
//! much tone does it take before the cell flips to ink?".

use serde::{Deserialize, Serialize};

/// The pattern used to spread ink across cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Matrix {
    /// 2×2 Bayer: 5 tones, a coarse and very graphic crosshatch.
    Bayer2,
    /// 4×4 Bayer: 17 tones. The default; reads as deliberate and "printed".
    #[default]
    Bayer4,
    /// 8×8 Bayer: 65 tones, finer steps and a less obvious grid.
    Bayer8,
    /// Interleaved gradient noise (Jimenez, 2014). Behaves like an ordered
    /// dither without a visible period, so it reads close to blue noise /
    /// film grain. Best for large soft surfaces where a crosshatch distracts.
    Noise,
}

const BAYER2: [u8; 4] = [0, 2, 3, 1];

#[rustfmt::skip]
const BAYER4: [u8; 16] = [
     0,  8,  2, 10,
    12,  4, 14,  6,
     3, 11,  1,  9,
    15,  7, 13,  5,
];

/// The 8×8 matrix is derived from the 4×4 one with the standard recurrence
/// `M(2n) = 4·M(n) + M(2)[block]`, evaluated at compile time.
const BAYER8: [u8; 64] = {
    let mut out = [0u8; 64];
    let mut y = 0;
    while y < 8 {
        let mut x = 0;
        while x < 8 {
            let fine = BAYER4[(y % 4) * 4 + (x % 4)];
            let coarse = BAYER2[(y / 4) * 2 + (x / 4)];
            out[y * 8 + x] = 4 * fine + coarse;
            x += 1;
        }
        y += 1;
    }
    out
};

impl Matrix {
    /// Every matrix, in the order shown in pickers.
    pub const ALL: [Matrix; 4] = [
        Matrix::Bayer2,
        Matrix::Bayer4,
        Matrix::Bayer8,
        Matrix::Noise,
    ];

    /// Human readable name for settings UIs.
    pub fn label(self) -> &'static str {
        match self {
            Matrix::Bayer2 => "Bayer 2×2",
            Matrix::Bayer4 => "Bayer 4×4",
            Matrix::Bayer8 => "Bayer 8×8",
            Matrix::Noise => "Noise",
        }
    }

    /// Threshold for the cell at (`cx`, `cy`), strictly inside `(0, 1)`.
    ///
    /// `(value + 0.5) / n²` spreads the thresholds evenly and keeps them away
    /// from exactly 0 and 1, so a tone of 0 never inks and a tone of 1 always
    /// does.
    #[inline]
    pub fn threshold(self, cx: u32, cy: u32) -> f32 {
        match self {
            Matrix::Bayer2 => {
                let v = BAYER2[((cy & 1) * 2 + (cx & 1)) as usize];
                (v as f32 + 0.5) / 4.0
            }
            Matrix::Bayer4 => {
                let v = BAYER4[((cy & 3) * 4 + (cx & 3)) as usize];
                (v as f32 + 0.5) / 16.0
            }
            Matrix::Bayer8 => {
                let v = BAYER8[((cy & 7) * 8 + (cx & 7)) as usize];
                (v as f32 + 0.5) / 64.0
            }
            Matrix::Noise => {
                // fract(52.9829189 * fract(dot(p, (0.06711056, 0.00583715))))
                let dot = cx as f32 * 0.067_110_56 + cy as f32 * 0.005_837_15;
                let v = (52.982_918 * dot.fract()).fract();
                v.clamp(1.0 / 512.0, 1.0 - 1.0 / 512.0)
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn is_permutation(values: &[u8]) -> bool {
        let mut seen = vec![false; values.len()];
        for &v in values {
            if v as usize >= values.len() || seen[v as usize] {
                return false;
            }
            seen[v as usize] = true;
        }
        true
    }

    #[test]
    fn bayer_matrices_hold_every_threshold_once() {
        assert!(is_permutation(&BAYER2));
        assert!(is_permutation(&BAYER4));
        assert!(is_permutation(&BAYER8));
    }

    #[test]
    fn a_quarter_tone_inks_a_quarter_of_a_tile() {
        // The defining property of ordered dithering: on a flat tone, the
        // share of inked cells in one tile equals the tone.
        for (matrix, n) in [
            (Matrix::Bayer2, 2),
            (Matrix::Bayer4, 4),
            (Matrix::Bayer8, 8),
        ] {
            let inked = (0..n)
                .flat_map(|y| (0..n).map(move |x| (x, y)))
                .filter(|&(x, y)| 0.25 > matrix.threshold(x, y))
                .count();
            assert_eq!(inked as u32, n * n / 4, "{matrix:?}");
        }
    }

    #[test]
    fn thresholds_stay_strictly_inside_the_unit_interval() {
        for matrix in Matrix::ALL {
            for y in 0..64 {
                for x in 0..64 {
                    let t = matrix.threshold(x, y);
                    assert!(t > 0.0 && t < 1.0, "{matrix:?} at {x},{y} gave {t}");
                }
            }
        }
    }
}
