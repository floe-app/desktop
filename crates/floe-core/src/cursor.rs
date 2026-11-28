//! Recorded pointer data and cursor smoothing.
//!
//! The Windows backend captures a clean plate. Its recorder stores
//! where the pointer was ([`CursorTrack`]) and the renderer draws its own
//! cursor on top, which is what makes smoothing, resizing and click effects
//! possible after the fact.

use serde::{Deserialize, Serialize};

use crate::{
    geometry::Vec2,
    spring::{Spring, SpringParams},
};

/// One sampled pointer position.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct CursorSample {
    /// Seconds since the recording started.
    pub t: f64,
    /// Position normalised to the captured surface.
    pub pos: Vec2,
}

/// Which mouse button was pressed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MouseButton {
    Left,
    Right,
    Middle,
}

/// A button press. Releases are not stored: zooming and click ripples only
/// care about the moment of the press.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct ClickEvent {
    /// Seconds since the recording started.
    pub t: f64,
    /// Position normalised to the captured surface.
    pub pos: Vec2,
    pub button: MouseButton,
}

/// The raw pointer recording: positions over time plus clicks.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct CursorTrack {
    pub samples: Vec<CursorSample>,
    pub clicks: Vec<ClickEvent>,
}

impl CursorTrack {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_empty(&self) -> bool {
        self.samples.is_empty()
    }

    /// Appends a position sample.
    ///
    /// Recorders poll the pointer at a fixed rate, and most of the time it is
    /// not moving. A run of identical positions is stored as just its first
    /// and last sample, which keeps tracks small without changing what
    /// [`position_at`](Self::position_at) returns. Samples that go back in
    /// time are ignored.
    pub fn push_sample(&mut self, t: f64, pos: Vec2) {
        let pos = pos.clamp_unit();
        if let [.., before, last] = self.samples.as_mut_slice() {
            if t < last.t {
                return;
            }
            if before.pos == pos && last.pos == pos {
                last.t = t;
                return;
            }
        } else if self.samples.last().is_some_and(|last| t < last.t) {
            return;
        }
        self.samples.push(CursorSample { t, pos });
    }

    /// Appends a button press.
    pub fn push_click(&mut self, t: f64, pos: Vec2, button: MouseButton) {
        self.clicks.push(ClickEvent {
            t,
            pos: pos.clamp_unit(),
            button,
        });
    }

    /// Time of the last recorded event, in seconds.
    pub fn duration(&self) -> f64 {
        let samples = self.samples.last().map_or(0.0, |s| s.t);
        let clicks = self.clicks.last().map_or(0.0, |c| c.t);
        samples.max(clicks)
    }

    /// Raw position at time `t`, linearly interpolated between samples and
    /// clamped to the first / last sample outside the recorded range.
    pub fn position_at(&self, t: f64) -> Vec2 {
        let Some(first) = self.samples.first() else {
            return Vec2::CENTER;
        };
        if t <= first.t {
            return first.pos;
        }
        // Index of the first sample strictly after `t`.
        let next = self.samples.partition_point(|sample| sample.t <= t);
        if next >= self.samples.len() {
            return self.samples[self.samples.len() - 1].pos;
        }
        let (a, b) = (self.samples[next - 1], self.samples[next]);
        let span = b.t - a.t;
        if span <= f64::EPSILON {
            return b.pos;
        }
        a.pos.lerp(b.pos, ((t - a.t) / span) as f32)
    }

    /// Runs the track through a spring and returns the smoothed path.
    ///
    /// `rate` is the simulation and output sample rate in Hz; `duration` is
    /// the length of the recording (the track may end earlier if the pointer
    /// stopped moving).
    pub fn smoothed(&self, smoothing: Smoothing, duration: f64, rate: f32) -> SmoothedCursor {
        let rate = rate.max(1.0);
        let frames = (duration.max(0.0) * rate as f64).ceil() as usize + 1;
        let mut positions = Vec::with_capacity(frames);

        match smoothing.spring() {
            // No smoothing: just resample the raw track.
            None => positions.extend((0..frames).map(|i| self.position_at(i as f64 / rate as f64))),
            Some(params) => {
                let start = self.position_at(0.0);
                let (mut x, mut y) = (Spring::at(start.x), Spring::at(start.y));
                let dt = 1.0 / rate;
                for frame in 0..frames {
                    let target = self.position_at(frame as f64 / rate as f64);
                    if frame > 0 {
                        x.step(target.x, &params, dt);
                        y.step(target.y, &params, dt);
                    }
                    positions.push(Vec2::new(x.value, y.value));
                }
            }
        }
        SmoothedCursor { rate, positions }
    }
}

/// How much the rendered cursor lags behind and glides after the real one.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Smoothing {
    /// Draw the cursor exactly where it was.
    Off,
    /// Removes hand jitter but stays tight to the real pointer.
    Subtle,
    /// The default: visibly fluid, still precise on clicks.
    #[default]
    Smooth,
    /// Slow, floaty movement for showcase videos.
    Cinematic,
}

impl Smoothing {
    pub const ALL: [Smoothing; 4] = [
        Smoothing::Off,
        Smoothing::Subtle,
        Smoothing::Smooth,
        Smoothing::Cinematic,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Smoothing::Off => "Off",
            Smoothing::Subtle => "Subtle",
            Smoothing::Smooth => "Smooth",
            Smoothing::Cinematic => "Cinematic",
        }
    }

    /// Spring parameters for this level, or `None` when smoothing is off.
    ///
    /// All levels are critically damped or slightly over: a cursor that
    /// overshoots its target looks like it missed the button.
    pub fn spring(self) -> Option<SpringParams> {
        match self {
            Smoothing::Off => None,
            Smoothing::Subtle => Some(SpringParams::from_response(0.22, 1.0)),
            Smoothing::Smooth => Some(SpringParams::from_response(0.42, 1.0)),
            Smoothing::Cinematic => Some(SpringParams::from_response(0.8, 1.05)),
        }
    }
}

/// A cursor path resampled at a fixed rate, ready for rendering.
#[derive(Clone, Debug, PartialEq)]
pub struct SmoothedCursor {
    rate: f32,
    positions: Vec<Vec2>,
}

impl SmoothedCursor {
    /// A cursor parked in the middle of the surface.
    pub fn resting() -> Self {
        SmoothedCursor {
            rate: 1.0,
            positions: vec![Vec2::CENTER],
        }
    }

    pub fn duration(&self) -> f64 {
        self.positions.len().saturating_sub(1) as f64 / self.rate as f64
    }

    /// Smoothed position at time `t` (seconds), interpolated between frames.
    pub fn position_at(&self, t: f64) -> Vec2 {
        let Some(&last) = self.positions.last() else {
            return Vec2::CENTER;
        };
        let frame = (t.max(0.0) * self.rate as f64) as f32;
        let index = frame.floor() as usize;
        if index + 1 >= self.positions.len() {
            return last;
        }
        self.positions[index].lerp(self.positions[index + 1], frame - index as f32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(points: &[(f64, f32, f32)]) -> CursorTrack {
        let mut track = CursorTrack::new();
        for &(t, x, y) in points {
            track.push_sample(t, Vec2::new(x, y));
        }
        track
    }

    #[test]
    fn position_is_interpolated_and_clamped() {
        let track = track(&[(1.0, 0.0, 0.0), (2.0, 1.0, 0.5)]);
        assert_eq!(track.position_at(0.0), Vec2::new(0.0, 0.0));
        assert_eq!(track.position_at(1.5), Vec2::new(0.5, 0.25));
        assert_eq!(track.position_at(9.0), Vec2::new(1.0, 0.5));
        assert_eq!(CursorTrack::new().position_at(1.0), Vec2::CENTER);
    }

    #[test]
    fn stationary_runs_are_compressed_without_changing_playback() {
        let mut track = CursorTrack::new();
        for i in 0..100 {
            track.push_sample(i as f64 * 0.01, Vec2::new(0.2, 0.2));
        }
        track.push_sample(1.5, Vec2::new(0.8, 0.2));
        assert_eq!(track.samples.len(), 3, "the hold collapses to its two ends");
        // Still holding right before the move starts…
        assert_eq!(track.position_at(0.9), Vec2::new(0.2, 0.2));
        // …and half-way through the move afterwards.
        let midway = track.position_at((0.99 + 1.5) / 2.0);
        assert!((midway.x - 0.5).abs() < 1e-4);
    }

    #[test]
    fn out_of_order_samples_are_ignored() {
        let mut track = track(&[(1.0, 0.1, 0.1), (2.0, 0.2, 0.2)]);
        track.push_sample(1.5, Vec2::new(0.9, 0.9));
        assert_eq!(track.samples.len(), 2);
    }

    #[test]
    fn smoothing_lags_behind_then_catches_up() {
        // The pointer teleports from left to right at t = 1s.
        let track = track(&[
            (0.0, 0.1, 0.5),
            (1.0, 0.1, 0.5),
            (1.001, 0.9, 0.5),
            (4.0, 0.9, 0.5),
        ]);
        let smooth = track.smoothed(Smoothing::Smooth, 4.0, 120.0);
        assert!((smooth.position_at(0.9).x - 0.1).abs() < 1e-3);
        let shortly_after = smooth.position_at(1.1).x;
        assert!(
            shortly_after > 0.1 && shortly_after < 0.9,
            "should be mid-glide: {shortly_after}"
        );
        assert!((smooth.position_at(3.5).x - 0.9).abs() < 1e-3);
        // Critically damped: never overshoots past the target.
        assert!((0..480).all(|i| smooth.position_at(i as f64 / 120.0).x <= 0.9 + 1e-3));
    }

    #[test]
    fn smoothing_off_reproduces_the_raw_track() {
        let track = track(&[(0.0, 0.0, 0.0), (1.0, 1.0, 1.0)]);
        let raw = track.smoothed(Smoothing::Off, 1.0, 60.0);
        assert!((raw.position_at(0.5).x - 0.5).abs() < 1e-3);
        assert_eq!(raw.duration(), 1.0);
    }
}
