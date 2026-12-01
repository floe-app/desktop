//! Ordered-dither backgrounds of version-1 scenes (Pack Ice, Polar Night, Ember,
//! Paper, Signal). New takes never use them; the code exists so an old take
//! still exports with the background it was recorded with.
//!
//! A [`Field`] gives each cell a tone from 0 (paper) to 1 (ink), a threshold
//! [`Matrix`] decides which way each cell rounds, and the [`Palette`] stop it
//! rounds to is the cell's colour. Each cell is one flat colour.

use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};

/// A straight 8-bit sRGB colour, stored as `#rrggbb` or `#rrggbbaa` in take files.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgba8 {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Rgba8 {
    /// Opaque colour from a `0xRRGGBB` literal.
    pub const fn rgb(hex: u32) -> Self {
        Rgba8 {
            r: ((hex >> 16) & 0xff) as u8,
            g: ((hex >> 8) & 0xff) as u8,
            b: (hex & 0xff) as u8,
            a: 0xff,
        }
    }

    /// Linear interpolation in sRGB, `t` in `0..=1`.
    pub fn mix(self, other: Rgba8, t: f32) -> Rgba8 {
        let t = t.clamp(0.0, 1.0);
        let lerp = |a: u8, b: u8| (a as f32 + (b as f32 - a as f32) * t).round() as u8;
        Rgba8 {
            r: lerp(self.r, other.r),
            g: lerp(self.g, other.g),
            b: lerp(self.b, other.b),
            a: lerp(self.a, other.a),
        }
    }

    /// Parses `#rgb`, `#rrggbb` or `#rrggbbaa`; the `#` is optional.
    pub fn parse_hex(text: &str) -> Option<Self> {
        let hex = text.trim().trim_start_matches('#');
        if !hex.is_ascii() {
            return None;
        }
        let nibble = |i: usize| u8::from_str_radix(&hex[i..i + 1], 16).ok();
        let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
        match hex.len() {
            3 => Some(Rgba8 {
                r: nibble(0)? * 17,
                g: nibble(1)? * 17,
                b: nibble(2)? * 17,
                a: 0xff,
            }),
            6 => Some(Rgba8 {
                r: byte(0)?,
                g: byte(2)?,
                b: byte(4)?,
                a: 0xff,
            }),
            8 => Some(Rgba8 {
                r: byte(0)?,
                g: byte(2)?,
                b: byte(4)?,
                a: byte(6)?,
            }),
            _ => None,
        }
    }

    pub fn to_hex(self) -> String {
        if self.a == 0xff {
            format!("#{:02x}{:02x}{:02x}", self.r, self.g, self.b)
        } else {
            format!("#{:02x}{:02x}{:02x}{:02x}", self.r, self.g, self.b, self.a)
        }
    }
}

impl Serialize for Rgba8 {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_hex())
    }
}

impl<'de> Deserialize<'de> for Rgba8 {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Rgba8::parse_hex(&text).ok_or_else(|| D::Error::custom(format!("invalid colour `{text}`")))
    }
}

/// Colours from paper (tone 0) to ink (tone 1). Always at least two.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub struct Palette(Vec<Rgba8>);

impl<'de> Deserialize<'de> for Palette {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let stops = Vec::<Rgba8>::deserialize(deserializer)?;
        if stops.len() < 2 {
            return Err(D::Error::custom(
                "a palette must contain at least two colours",
            ));
        }
        Ok(Self(stops))
    }
}

impl Palette {
    /// The stop for `tone`: the tone falls between two stops, and the cell takes
    /// the upper one when the remainder exceeds its `threshold`.
    fn pick(&self, tone: f32, threshold: f32) -> Rgba8 {
        let last = self.0.len() - 1;
        let position = tone.clamp(0.0, 1.0) * last as f32;
        let base = position.floor();
        let index = (base as usize + usize::from(position - base > threshold)).min(last);
        self.0[index]
    }
}

/// How much ink each point wants. Positions are `u`, `v` in `0..=1`, `v` down.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Field {
    Flat {
        tone: f32,
    },
    /// A ramp across the surface; `angle` in degrees, 0 = left to right.
    Linear {
        angle: f32,
    },
    /// Full ink at (`cx`, `cy`), paper at `radius` (in surface heights).
    Radial {
        cx: f32,
        cy: f32,
        radius: f32,
        falloff: f32,
    },
    /// Domain-warped noise. `speed` is kept for the file format; backgrounds are static.
    Drift {
        scale: f32,
        speed: f32,
        seed: u32,
    },
    /// Interfering sine waves. `speed` is ignored, as above.
    Waves {
        frequency: f32,
        speed: f32,
    },
    /// Voronoi plates with paper cracks. `speed` is ignored, as above.
    Floes {
        scale: f32,
        speed: f32,
        seed: u32,
    },
}

impl Field {
    /// Tone at (`u`, `v`) on a surface `aspect` times wider than tall.
    pub fn tone(&self, u: f32, v: f32, aspect: f32) -> f32 {
        let tone = match *self {
            Field::Flat { tone } => tone,
            Field::Linear { angle } => {
                let (sin, cos) = angle.to_radians().sin_cos();
                // Normalised so the ramp spans exactly corner to corner.
                let reach = (cos.abs() + sin.abs()).max(1e-6);
                0.5 + ((u - 0.5) * cos + (v - 0.5) * sin) / reach
            }
            Field::Radial {
                cx,
                cy,
                radius,
                falloff,
            } => {
                let (dx, dy) = ((u - cx) * aspect, v - cy);
                let distance = (dx * dx + dy * dy).sqrt() / radius.max(1e-6);
                (1.0 - distance).max(0.0).powf(falloff.max(0.05))
            }
            Field::Drift { scale, seed, .. } => drift(u * aspect * scale, v * scale, seed),
            Field::Waves { frequency, .. } => {
                let (x, y) = (u * aspect, v);
                let a = (x * frequency).sin();
                let b = ((x * 0.6 + y) * frequency * 0.8).sin();
                let c = ((x - y * 1.3) * frequency * 0.5).sin();
                0.5 + (a + b + c) / 6.0
            }
            Field::Floes { scale, seed, .. } => floes(u * aspect * scale, v * scale, seed),
        };
        tone.clamp(0.0, 1.0)
    }
}

/// Integer lattice hash to `[0, 1)`.
fn hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1)
        ^ (y as u32).wrapping_mul(0x85EB_CA77)
        ^ seed.wrapping_mul(0xC2B2_AE3D);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / (1u32 << 24) as f32
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (ix, iy) = (x0 as i32, y0 as i32);
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let top = hash(ix, iy, seed) * (1.0 - sx) + hash(ix + 1, iy, seed) * sx;
    let bottom = hash(ix, iy + 1, seed) * (1.0 - sx) + hash(ix + 1, iy + 1, seed) * sx;
    top * (1.0 - sy) + bottom * sy
}

/// Octaves of value noise, each twice as fine and half as strong, in `[0, 1)`.
fn fbm(mut x: f32, mut y: f32, seed: u32, octaves: u32) -> f32 {
    let (mut sum, mut amplitude, mut total) = (0.0, 0.5, 0.0);
    for octave in 0..octaves {
        sum += value_noise(x, y, seed.wrapping_add(octave)) * amplitude;
        total += amplitude;
        amplitude *= 0.5;
        x = x * 2.0 + 17.3;
        y = y * 2.0 - 9.1;
    }
    sum / total
}

fn drift(x: f32, y: f32, seed: u32) -> f32 {
    let warp_x = fbm(x, y, seed, 3);
    let warp_y = fbm(x - 5.2, y + 1.3, seed.wrapping_add(11), 3);
    let noise = fbm(x + 1.8 * warp_x, y + 1.8 * warp_y, seed.wrapping_add(23), 4);
    smoothstep(0.22, 0.78, noise)
}

fn floes(x: f32, y: f32, seed: u32) -> f32 {
    let (cell_x, cell_y) = (x.floor() as i32, y.floor() as i32);
    // Distances to the nearest and second nearest plate centres.
    let (mut f1, mut f2) = (f32::MAX, f32::MAX);
    let mut nearest = (0, 0);
    for oy in -1..=1 {
        for ox in -1..=1 {
            let (gx, gy) = (cell_x + ox, cell_y + oy);
            let phase = hash(gx, gy, seed.wrapping_add(7)) * std::f32::consts::TAU;
            let jitter_x = 0.5 + 0.34 * (hash(gx, gy, seed) - 0.5) * 2.0 + 0.12 * phase.sin();
            let jitter_y =
                0.5 + 0.34 * (hash(gx, gy, seed.wrapping_add(3)) - 0.5) * 2.0 + 0.12 * phase.cos();
            let (dx, dy) = (gx as f32 + jitter_x - x, gy as f32 + jitter_y - y);
            let distance = (dx * dx + dy * dy).sqrt();
            if distance < f1 {
                f2 = f1;
                f1 = distance;
                nearest = (gx, gy);
            } else if distance < f2 {
                f2 = distance;
            }
        }
    }
    // `f2 - f1` is zero on a plate boundary, which leaves cracks of even width.
    let edge = smoothstep(0.03, 0.11, f2 - f1);
    let plate = 0.16 + 0.84 * hash(nearest.0, nearest.1, seed.wrapping_add(41));
    plate * edge
}

/// The threshold pattern that spreads ink across cells.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Matrix {
    Bayer2,
    #[default]
    Bayer4,
    Bayer8,
    /// Interleaved gradient noise (Jimenez, 2014).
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

/// `M(2n) = 4 M(n) + M(2)`, evaluated at compile time.
const BAYER8: [u8; 64] = {
    let mut out = [0u8; 64];
    let mut y = 0;
    while y < 8 {
        let mut x = 0;
        while x < 8 {
            out[y * 8 + x] = 4 * BAYER4[(y % 4) * 4 + (x % 4)] + BAYER2[(y / 4) * 2 + (x / 4)];
            x += 1;
        }
        y += 1;
    }
    out
};

impl Matrix {
    /// Threshold of the cell at (`cx`, `cy`), strictly inside `(0, 1)` so tone 0
    /// never inks and tone 1 always does.
    fn threshold(self, cx: u32, cy: u32) -> f32 {
        match self {
            Matrix::Bayer2 => (BAYER2[((cy & 1) * 2 + (cx & 1)) as usize] as f32 + 0.5) / 4.0,
            Matrix::Bayer4 => (BAYER4[((cy & 3) * 4 + (cx & 3)) as usize] as f32 + 0.5) / 16.0,
            Matrix::Bayer8 => (BAYER8[((cy & 7) * 8 + (cx & 7)) as usize] as f32 + 0.5) / 64.0,
            Matrix::Noise => {
                let dot = cx as f32 * 0.067_110_56 + cy as f32 * 0.005_837_15;
                (52.982_918 * dot.fract())
                    .fract()
                    .clamp(1.0 / 512.0, 1.0 - 1.0 / 512.0)
            }
        }
    }
}

/// A dithered background as stored in version-1 take files.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DitherSpec {
    pub field: Field,
    /// Multiplied into `field`.
    #[serde(default)]
    pub mask: Option<Field>,
    #[serde(default)]
    pub matrix: Matrix,
    /// Cell edge in pixels.
    #[serde(default = "default_cell")]
    pub cell: u32,
    pub palette: Palette,
    /// Contrast around mid-grey.
    #[serde(default = "default_gain")]
    pub gain: f32,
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
    fn tone(&self, u: f32, v: f32, aspect: f32) -> f32 {
        let mut tone = self.field.tone(u, v, aspect);
        if let Some(mask) = &self.mask {
            tone *= mask.tone(u, v, aspect);
        }
        (tone - 0.5) * self.gain + 0.5 + self.bias
    }

    /// RGBA pixels, `width * height * 4` bytes, rows top to bottom.
    pub fn render(&self, width: u32, height: u32) -> Vec<u8> {
        let (width, height) = (width as usize, height as usize);
        let mut out = vec![0u8; width * height * 4];
        if width == 0 || height == 0 {
            return out;
        }
        let cell = self.cell.max(1) as usize;
        let aspect = width as f32 / height as f32;
        let row_bytes = width * 4;
        // Resolve one row of cells, then copy it into the cell's pixel rows.
        let mut line = vec![0u8; row_bytes];
        for row in 0..height.div_ceil(cell) {
            let v = ((row as f32 + 0.5) * cell as f32 / height as f32).min(1.0);
            for column in 0..width.div_ceil(cell) {
                let u = ((column as f32 + 0.5) * cell as f32 / width as f32).min(1.0);
                let threshold = self.matrix.threshold(column as u32, row as u32);
                let c = self.palette.pick(self.tone(u, v, aspect), threshold);
                let end = ((column + 1) * cell).min(width);
                for pixel in line[column * cell * 4..end * 4].as_chunks_mut::<4>().0 {
                    *pixel = [c.r, c.g, c.b, c.a];
                }
            }
            for y in row * cell..((row + 1) * cell).min(height) {
                out[y * row_bytes..(y + 1) * row_bytes].copy_from_slice(&line);
            }
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const PAPER: Rgba8 = Rgba8::rgb(0x0b0d10);
    const INK: Rgba8 = Rgba8::rgb(0xe9f1f5);

    fn ramp(cell: u32) -> DitherSpec {
        DitherSpec {
            field: Field::Linear { angle: 0.0 },
            mask: None,
            matrix: Matrix::Bayer4,
            cell,
            palette: Palette(vec![PAPER, INK]),
            gain: 1.0,
            bias: 0.0,
        }
    }

    #[test]
    fn hex_round_trips() {
        for text in ["#0b0d10", "#ff5b3a", "#7fe3ff80"] {
            assert_eq!(Rgba8::parse_hex(text).unwrap().to_hex(), text);
        }
        assert_eq!(Rgba8::parse_hex("#fff"), Some(Rgba8::rgb(0xffffff)));
        assert_eq!(Rgba8::parse_hex("nope"), None);
        assert_eq!(Rgba8::parse_hex("#ггг"), None);
    }

    #[test]
    fn palettes_need_two_colours() {
        for value in ["[]", r##"["#101010"]"##] {
            assert!(serde_json::from_str::<Palette>(value).is_err());
        }
        let json = r##"["#0b0d10","#e9f1f5"]"##;
        let palette: Palette = serde_json::from_str(json).unwrap();
        assert_eq!(serde_json::to_string(&palette).unwrap(), json);
    }

    #[test]
    fn pick_clamps_to_the_ends() {
        let palette = Palette(vec![PAPER, Rgba8::rgb(0x808080), INK]);
        for threshold in [0.03, 0.5, 0.97] {
            assert_eq!(palette.pick(-3.0, threshold), PAPER);
            assert_eq!(palette.pick(0.0, threshold), PAPER);
            assert_eq!(palette.pick(1.0, threshold), INK);
            assert_eq!(palette.pick(7.5, threshold), INK);
        }
    }

    #[test]
    fn bayer_matrices_spread_a_flat_tone_evenly() {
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
        for matrix in [
            Matrix::Bayer2,
            Matrix::Bayer4,
            Matrix::Bayer8,
            Matrix::Noise,
        ] {
            for (x, y) in (0..64).flat_map(|y| (0..64).map(move |x| (x, y))) {
                let t = matrix.threshold(x, y);
                assert!(t > 0.0 && t < 1.0, "{matrix:?} at {x},{y} gave {t}");
            }
        }
    }

    #[test]
    fn every_field_stays_in_range() {
        let fields = [
            Field::Flat { tone: 0.4 },
            Field::Linear { angle: 30.0 },
            Field::Radial {
                cx: 0.5,
                cy: 0.5,
                radius: 0.6,
                falloff: 1.5,
            },
            Field::Drift {
                scale: 3.0,
                speed: 0.2,
                seed: 7,
            },
            Field::Waves {
                frequency: 9.0,
                speed: 0.5,
            },
            Field::Floes {
                scale: 5.0,
                speed: 0.1,
                seed: 3,
            },
        ];
        for field in fields {
            for step in 0..400 {
                let (u, v) = ((step % 20) as f32 / 19.0, (step / 20) as f32 / 19.0);
                let tone = field.tone(u, v, 1.6);
                assert!((0.0..=1.0).contains(&tone), "{field:?} gave {tone}");
            }
        }
    }

    #[test]
    fn a_ramp_gets_denser_towards_the_ink_side() {
        let (w, h) = (128, 16);
        let pixels = ramp(1).render(w, h);
        let inked = |from: u32, to: u32| {
            (0..h)
                .flat_map(|y| (from..to).map(move |x| (x, y)))
                .filter(|&(x, y)| pixels[((y * w + x) * 4) as usize] == INK.r)
                .count()
        };
        let (left, middle, right) = (inked(0, 32), inked(48, 80), inked(96, 128));
        assert!(left < middle && middle < right, "{left} {middle} {right}");
    }

    #[test]
    fn cells_are_flat_blocks_of_palette_colours() {
        let pixels = ramp(4).render(32, 32);
        let at = |x: usize, y: usize| &pixels[(y * 32 + x) * 4..(y * 32 + x) * 4 + 4];
        for (bx, by) in (0..8).flat_map(|y| (0..8).map(move |x| (x, y))) {
            let first = at(bx * 4, by * 4);
            assert!(
                first == [PAPER.r, PAPER.g, PAPER.b, 255] || first == [INK.r, INK.g, INK.b, 255]
            );
            for (x, y) in (0..4).flat_map(|y| (0..4).map(move |x| (x, y))) {
                assert_eq!(at(bx * 4 + x, by * 4 + y), first);
            }
        }
    }

    #[test]
    fn odd_sizes_fill_the_buffer_exactly() {
        for (w, h) in [(1, 1), (7, 5), (33, 17), (0, 9)] {
            assert_eq!(ramp(4).render(w, h).len(), (w * h * 4) as usize);
        }
    }
}
