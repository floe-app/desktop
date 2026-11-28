//! Tone fields: procedural functions that say how much ink a cell wants.
//!
//! Every field maps a normalised position (`u`, `v` in `0..=1`, `v` pointing
//! down) and a time in seconds to a tone in `0..=1`. Fields are pure and
//! deterministic, so the same inputs always produce the same dots. That is
//! what keeps animated dithers calm: a cell only flips when its tone actually
//! crosses its threshold.

use serde::{Deserialize, Serialize};

/// A procedural tone source.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Field {
    /// The same tone everywhere. Useful for flat halftone fills.
    Flat { tone: f32 },

    /// A straight ramp from paper to ink.
    ///
    /// `angle` is in degrees: `0` grows left→right, `90` grows top→bottom.
    Linear { angle: f32 },

    /// A halo that is full ink at (`cx`, `cy`) and fades to paper at
    /// `radius` (in units of the surface height). `falloff` bends the fade:
    /// `1.0` is linear, larger values pull the glow tighter to the centre.
    Radial {
        cx: f32,
        cy: f32,
        radius: f32,
        falloff: f32,
    },

    /// Slowly drifting, domain-warped fractal noise. Reads as fog or water.
    Drift { scale: f32, speed: f32, seed: u32 },

    /// Interfering sine waves; a retro "plasma" look.
    Waves { frequency: f32, speed: f32 },

    /// Floe's signature field: drifting plates of pack ice.
    ///
    /// A Voronoi diagram where every plate gets its own flat tone and the
    /// cracks between plates stay paper. Once dithered, each plate becomes a
    /// distinct halftone density.
    Floes { scale: f32, speed: f32, seed: u32 },
}

impl Field {
    /// Tone at (`u`, `v`).
    ///
    /// `aspect` is the surface width divided by its height. It keeps noise
    /// and circles isotropic on non-square surfaces.
    pub fn tone(&self, u: f32, v: f32, aspect: f32, time: f32) -> f32 {
        let tone = match *self {
            Field::Flat { tone } => tone,
            Field::Linear { angle } => {
                let (sin, cos) = angle.to_radians().sin_cos();
                // Normalise so the ramp spans exactly corner to corner.
                let reach = (cos.abs() + sin.abs()).max(1e-6);
                0.5 + ((u - 0.5) * cos + (v - 0.5) * sin) / reach
            }
            Field::Radial {
                cx,
                cy,
                radius,
                falloff,
            } => {
                let dx = (u - cx) * aspect;
                let dy = v - cy;
                let distance = (dx * dx + dy * dy).sqrt() / radius.max(1e-6);
                (1.0 - distance).max(0.0).powf(falloff.max(0.05))
            }
            Field::Drift { scale, speed, seed } => drift(u * aspect, v, scale, time * speed, seed),
            Field::Waves { frequency, speed } => {
                let (x, y, t) = (u * aspect, v, time * speed);
                let a = (x * frequency + t).sin();
                let b = ((x * 0.6 + y) * frequency * 0.8 - t * 0.7).sin();
                let c = ((x - y * 1.3) * frequency * 0.5 + t * 0.4).sin();
                0.5 + (a + b + c) / 6.0
            }
            Field::Floes { scale, speed, seed } => floes(u * aspect, v, scale, time * speed, seed),
        };
        tone.clamp(0.0, 1.0)
    }

    /// Whether the field changes over time (and so is worth animating).
    pub fn is_animated(&self) -> bool {
        match *self {
            Field::Flat { .. } | Field::Linear { .. } | Field::Radial { .. } => false,
            Field::Drift { speed, .. }
            | Field::Waves { speed, .. }
            | Field::Floes { speed, .. } => speed != 0.0,
        }
    }
}

// --- noise helpers ------------------------------------------------------------

/// Integer lattice hash → `[0, 1)`. A few rounds of multiply/xorshift are
/// plenty for visual noise and keep the crate dependency-free.
#[inline]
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

#[inline]
fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Smoothly interpolated value noise in `[0, 1)`.
fn value_noise(x: f32, y: f32, seed: u32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let (ix, iy) = (x0 as i32, y0 as i32);
    // Hermite fade so the lattice does not show as creases.
    let (sx, sy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
    let top = hash(ix, iy, seed) * (1.0 - sx) + hash(ix + 1, iy, seed) * sx;
    let bottom = hash(ix, iy + 1, seed) * (1.0 - sx) + hash(ix + 1, iy + 1, seed) * sx;
    top * (1.0 - sy) + bottom * sy
}

/// Fractal Brownian motion: octaves of value noise, each twice as fine and
/// half as strong as the previous one. Normalised back to `[0, 1)`.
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

/// Domain-warped fbm: the lookup position is itself displaced by noise, which
/// turns blobby noise into flowing, smoke-like shapes.
fn drift(x: f32, y: f32, scale: f32, t: f32, seed: u32) -> f32 {
    let (px, py) = (x * scale, y * scale);
    let warp_x = fbm(px + t * 0.35, py - t * 0.2, seed, 3);
    let warp_y = fbm(
        px - 5.2 - t * 0.15,
        py + 1.3 + t * 0.25,
        seed.wrapping_add(11),
        3,
    );
    let noise = fbm(
        px + 1.8 * warp_x + t * 0.1,
        py + 1.8 * warp_y,
        seed.wrapping_add(23),
        4,
    );
    smoothstep(0.22, 0.78, noise)
}

/// Pack ice: Voronoi plates with flat per-plate tones and paper cracks.
fn floes(x: f32, y: f32, scale: f32, t: f32, seed: u32) -> f32 {
    let (px, py) = (x * scale, y * scale);
    let (cell_x, cell_y) = (px.floor() as i32, py.floor() as i32);

    // Track the nearest (f1) and second nearest (f2) plate centres.
    let (mut f1, mut f2) = (f32::MAX, f32::MAX);
    let mut nearest = (0, 0);
    for oy in -1..=1 {
        for ox in -1..=1 {
            let (gx, gy) = (cell_x + ox, cell_y + oy);
            // Each lattice cell owns one centre, jittered inside the cell and
            // bobbing on a small circle so the pack drifts over time.
            let phase = hash(gx, gy, seed.wrapping_add(7)) * std::f32::consts::TAU;
            let jitter_x = 0.5 + 0.34 * (hash(gx, gy, seed) - 0.5) * 2.0 + 0.12 * (t + phase).sin();
            let jitter_y = 0.5
                + 0.34 * (hash(gx, gy, seed.wrapping_add(3)) - 0.5) * 2.0
                + 0.12 * (t * 0.8 + phase).cos();
            let dx = gx as f32 + jitter_x - px;
            let dy = gy as f32 + jitter_y - py;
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

    // `f2 - f1` is zero exactly on a plate boundary and grows towards the
    // plate's interior, which gives clean cracks of even width.
    let edge = smoothstep(0.03, 0.11, f2 - f1);
    let plate = 0.16 + 0.84 * hash(nearest.0, nearest.1, seed.wrapping_add(41));
    plate * edge
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIELDS: [Field; 6] = [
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

    #[test]
    fn every_field_stays_in_range_and_is_deterministic() {
        for field in FIELDS {
            for step in 0..400 {
                let (u, v) = ((step % 20) as f32 / 19.0, (step / 20) as f32 / 19.0);
                let tone = field.tone(u, v, 1.6, 2.5);
                assert!((0.0..=1.0).contains(&tone), "{field:?} gave {tone}");
                assert_eq!(tone, field.tone(u, v, 1.6, 2.5));
            }
        }
    }

    #[test]
    fn linear_ramp_spans_corner_to_corner() {
        let ramp = Field::Linear { angle: 0.0 };
        assert!(ramp.tone(0.0, 0.5, 1.0, 0.0) < 0.01);
        assert!(ramp.tone(1.0, 0.5, 1.0, 0.0) > 0.99);
        let diagonal = Field::Linear { angle: 45.0 };
        assert!(diagonal.tone(0.0, 0.0, 1.0, 0.0) < 0.01);
        assert!(diagonal.tone(1.0, 1.0, 1.0, 0.0) > 0.99);
    }

    #[test]
    fn radial_peaks_at_its_centre() {
        let halo = Field::Radial {
            cx: 0.3,
            cy: 0.7,
            radius: 0.5,
            falloff: 1.0,
        };
        assert!(halo.tone(0.3, 0.7, 1.0, 0.0) > 0.99);
        assert_eq!(halo.tone(0.3, 0.1, 1.0, 0.0), 0.0);
    }
}
