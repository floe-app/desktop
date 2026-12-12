//! Recorded pointer data and cursor smoothing.
//!
//! The Windows backend captures a clean plate. Its recorder stores
//! where the pointer was ([`CursorTrack`]) and the renderer draws its own
//! cursor on top, which is what makes smoothing, resizing and click effects
//! possible after the fact.

use serde::{Deserialize, Serialize};

use crate::{
    geometry::Vec2,
    sampled::Sampled,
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

/// The ring drawn around a click while clicks are shown.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ripple {
    /// When the click happened, in seconds since the recording started.
    pub t: f64,
    /// How far the ring is through its life: 0 at the click, 1 when it is gone.
    pub progress: f32,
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

    /// Put the samples and clicks in time order, which every lookup here relies on.
    /// Recorders store them in order already, and the sort keeps such a track as it
    /// is; a track edited by hand may not be in order. Stable, so events at the same
    /// time keep their order.
    pub fn sort_by_time(&mut self) {
        self.samples.sort_by(|a, b| a.t.total_cmp(&b.t));
        self.clicks.sort_by(|a, b| a.t.total_cmp(&b.t));
    }

    /// How long the ring of a click stays on screen, in seconds.
    pub const RIPPLE_SECONDS: f64 = 0.45;

    /// The ring of the latest click at or before `t`, while it is still on screen.
    /// Clicks must be in time order: recorders store them so, and a track read from
    /// disk is put in order with [`sort_by_time`](Self::sort_by_time).
    pub fn ripple_at(&self, t: f64) -> Option<Ripple> {
        let pressed = self.clicks.partition_point(|click| click.t <= t);
        let click = self.clicks[..pressed].last()?;
        let age = t - click.t;
        if age >= Self::RIPPLE_SECONDS {
            return None;
        }
        Some(Ripple {
            t: click.t,
            progress: (age / Self::RIPPLE_SECONDS) as f32,
        })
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
        let frames = Sampled::<Vec2>::frame_count(duration, rate);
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
        SmoothedCursor(Sampled {
            rate,
            frames: positions,
        })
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
pub struct SmoothedCursor(Sampled<Vec2>);

impl SmoothedCursor {
    /// A cursor parked in the middle of the surface.
    pub fn resting() -> Self {
        SmoothedCursor(Sampled {
            rate: 1.0,
            frames: vec![Vec2::CENTER],
        })
    }

    pub fn duration(&self) -> f64 {
        self.0.duration()
    }

    /// Smoothed position at time `t` (seconds), interpolated between frames.
    pub fn position_at(&self, t: f64) -> Vec2 {
        self.0.at(t).unwrap_or(Vec2::CENTER)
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
    fn a_track_out_of_order_is_sorted_for_lookups() {
        let at = |t: f64, x: f32| ClickEvent {
            t,
            pos: Vec2::new(x, 0.5),
            button: MouseButton::Left,
        };
        let mut track = CursorTrack {
            samples: vec![
                CursorSample {
                    t: 2.,
                    pos: Vec2::new(1., 0.),
                },
                CursorSample {
                    t: 0.,
                    pos: Vec2::new(0., 0.),
                },
            ],
            clicks: vec![at(3., 0.3), at(1., 0.1)],
        };
        track.sort_by_time();
        assert_eq!(track.position_at(1.).x, 0.5);
        // The ring at 1.2 s is the click at 1 s, not one at 3 s that has not happened.
        assert_eq!(track.ripple_at(1.2).map(|r| r.t), Some(1.));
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
    fn a_click_ripple_grows_then_disappears() {
        let mut track = CursorTrack::new();
        track.push_click(1.0, Vec2::new(0.3, 0.3), MouseButton::Left);
        track.push_click(3.0, Vec2::new(0.6, 0.6), MouseButton::Left);
        assert_eq!(track.ripple_at(0.9), None);
        let start = track.ripple_at(1.0).expect("ring at the click");
        assert_eq!((start.t, start.progress), (1.0, 0.0));
        let half = track
            .ripple_at(1.0 + CursorTrack::RIPPLE_SECONDS / 2.)
            .unwrap();
        assert!((half.progress - 0.5).abs() < 1e-4);
        assert_eq!(
            track.ripple_at(1.0 + CursorTrack::RIPPLE_SECONDS + 1e-9),
            None
        );
        assert_eq!(track.ripple_at(3.1).map(|r| r.t), Some(3.0));
        assert_eq!(CursorTrack::new().ripple_at(1.0), None);
    }

    #[test]
    fn smoothing_off_reproduces_the_raw_track() {
        let track = track(&[(0.0, 0.0, 0.0), (1.0, 1.0, 1.0)]);
        let raw = track.smoothed(Smoothing::Off, 1.0, 60.0);
        assert!((raw.position_at(0.5).x - 0.5).abs() < 1e-3);
        assert_eq!(raw.duration(), 1.0);
    }
}
