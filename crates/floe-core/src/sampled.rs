//! Values simulated at a fixed rate and read back at any time.
use crate::{camera::Camera, geometry::Vec2};

/// Values that can be blended linearly: `t = 0` gives `self`, `t = 1` gives `other`.
pub(crate) trait Lerp: Copy {
    fn lerp(self, other: Self, t: f32) -> Self;
}
impl Lerp for Vec2 {
    fn lerp(self, other: Self, t: f32) -> Self {
        Vec2::lerp(self, other, t)
    }
}
impl Lerp for Camera {
    fn lerp(self, other: Self, t: f32) -> Self {
        Camera::lerp(self, other, t)
    }
}

/// Samples taken at `0, 1/rate, 2/rate, …` seconds.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Sampled<T> {
    pub(crate) rate: f32,
    pub(crate) frames: Vec<T>,
}

impl<T: Lerp> Sampled<T> {
    /// How many samples cover `duration` seconds at `rate`, both ends included.
    pub(crate) fn frame_count(duration: f64, rate: f32) -> usize {
        (duration.max(0.0) * rate as f64).ceil() as usize + 1
    }

    /// The value at time `t` (seconds), interpolated between samples and held after
    /// the last one. `None` only when there are no samples.
    pub(crate) fn at(&self, t: f64) -> Option<T> {
        let &last = self.frames.last()?;
        let frame = (t.max(0.0) * self.rate as f64) as f32;
        let index = frame.floor() as usize;
        if index + 1 >= self.frames.len() {
            return Some(last);
        }
        Some(self.frames[index].lerp(self.frames[index + 1], frame - index as f32))
    }

    /// The time of the last sample, in seconds.
    pub(crate) fn duration(&self) -> f64 {
        self.frames.len().saturating_sub(1) as f64 / self.rate as f64
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_interpolate_and_hold_the_last_value() {
        let path = Sampled {
            rate: 2.0,
            frames: vec![Vec2::new(0., 0.), Vec2::new(1., 0.), Vec2::new(1., 1.)],
        };
        assert_eq!(Sampled::<Vec2>::frame_count(1.0, 2.0), 3);
        assert_eq!(Sampled::<Vec2>::frame_count(-1.0, 2.0), 1);
        assert_eq!(path.duration(), 1.0);
        assert_eq!(path.at(-1.0), Some(Vec2::new(0., 0.)));
        assert_eq!(path.at(0.25), Some(Vec2::new(0.5, 0.)));
        assert_eq!(path.at(0.75), Some(Vec2::new(1., 0.5)));
        assert_eq!(path.at(9.0), Some(Vec2::new(1., 1.)));
        let empty: Sampled<Vec2> = Sampled {
            rate: 1.0,
            frames: Vec::new(),
        };
        assert_eq!(empty.at(0.0), None);
    }
}
