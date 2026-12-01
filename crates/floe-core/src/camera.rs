//! The virtual camera.
//!
//! A [`Camera`] describes which part of the recorded surface is visible. A
//! [`CameraPath`] is that camera precomputed for every moment of a recording:
//! zoom segments provide the *target*, and a spring turns the target's jumps
//! into smooth, continuous motion.

use crate::{
    cursor::SmoothedCursor,
    geometry::{Rect, Vec2},
    spring::{Spring, SpringParams},
    zoom::{ZoomFocus, ZoomSegment},
};

/// How far ahead (seconds) the camera looks along the cursor path while
/// following. A spring always lags its target; aiming at where the cursor is
/// *about to be* makes the camera arrive together with it instead of
/// trailing behind.
const FOLLOW_LOOKAHEAD: f64 = 0.3;

/// Fraction of the visible half-extent the cursor may roam before the camera
/// starts to pan. Without a dead zone the camera would mirror every tiny hand
/// movement, which is tiring to watch.
const FOLLOW_DEAD_ZONE: f32 = 0.45;

/// Distance (surface units) under which a camera spring counts as arrived,
/// about 0.04 px on a 4K frame. A spring only approaches its target, so
/// without this the camera would never return exactly to rest after a zoom.
const REST: f32 = 1e-5;

/// A view onto the normalised recording surface.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    /// The surface point shown in the middle of the frame.
    pub center: Vec2,
    /// Magnification, `1.0` = the whole surface is visible.
    pub scale: f32,
}

impl Camera {
    /// The camera at rest: everything visible.
    pub const IDENTITY: Camera = Camera {
        center: Vec2::CENTER,
        scale: 1.0,
    };

    /// Half of the visible extent, in surface units.
    fn half_extent(self) -> f32 {
        0.5 / self.scale.max(1.0)
    }

    /// Returns the camera adjusted so it never shows anything outside the
    /// surface: the scale is at least 1 and the centre is pulled inwards.
    pub fn clamped(self) -> Camera {
        let scale = self.scale.max(1.0);
        let half = 0.5 / scale;
        Camera {
            scale,
            center: Vec2::new(
                self.center.x.clamp(half, 1.0 - half),
                self.center.y.clamp(half, 1.0 - half),
            ),
        }
    }

    /// The visible part of the surface.
    pub fn viewport(self) -> Rect {
        let half = self.half_extent();
        Rect::new(
            self.center.x - half,
            self.center.y - half,
            2.0 * half,
            2.0 * half,
        )
    }

    /// Maps a surface point to its position inside the frame, where `(0, 0)`
    /// is the frame's top-left and `(1, 1)` its bottom-right. Points outside
    /// the viewport map outside `0..=1`.
    pub fn project(self, point: Vec2) -> Vec2 {
        let scale = self.scale.max(1.0);
        Vec2::new(
            (point.x - self.center.x) * scale + 0.5,
            (point.y - self.center.y) * scale + 0.5,
        )
    }

    fn lerp(self, other: Camera, t: f32) -> Camera {
        Camera {
            center: self.center.lerp(other.center, t),
            scale: self.scale + (other.scale - self.scale) * t,
        }
    }
}

/// The spring used for camera moves when a scene does not override it:
/// critically damped, settling in a little under a second.
pub fn default_camera_spring() -> SpringParams {
    SpringParams::from_response(0.95, 1.0)
}

/// A camera sampled at a fixed rate for the whole recording.
#[derive(Clone, Debug, PartialEq)]
pub struct CameraPath {
    rate: f32,
    frames: Vec<Camera>,
}

impl CameraPath {
    /// A path that never moves.
    pub fn identity() -> Self {
        CameraPath {
            rate: 1.0,
            frames: vec![Camera::IDENTITY],
        }
    }

    /// Simulates the camera over `duration` seconds.
    ///
    /// For each frame the *target* camera is derived from the active zoom
    /// segment (or the identity camera between segments), then three springs
    /// (centre x, centre y, scale) chase that target.
    pub fn build(
        duration: f64,
        segments: &[ZoomSegment],
        cursor: &SmoothedCursor,
        spring: &SpringParams,
        rate: f32,
    ) -> Self {
        let rate = rate.max(1.0);
        let dt = 1.0 / rate;
        let frame_count = (duration.max(0.0) * rate as f64).ceil() as usize + 1;

        let mut frames = Vec::with_capacity(frame_count);
        let (mut x, mut y, mut scale) = (Spring::at(0.5), Spring::at(0.5), Spring::at(1.0));
        // The follow anchor persists between frames so the dead zone works,
        // and is reset whenever a different segment becomes active.
        let mut anchor = Vec2::CENTER;
        let mut active_segment: Option<u64> = None;

        for frame in 0..frame_count {
            let t = frame as f64 / rate as f64;
            let segment = segments.iter().find(|segment| segment.contains(t));

            let target = match segment {
                None => {
                    active_segment = None;
                    Camera::IDENTITY
                }
                Some(segment) => {
                    let target_scale = segment.scale.max(1.0);
                    let center = match segment.focus {
                        ZoomFocus::Fixed { point } => point,
                        ZoomFocus::FollowCursor => {
                            let ahead = cursor.position_at(t + FOLLOW_LOOKAHEAD);
                            if active_segment != Some(segment.id) {
                                anchor = ahead;
                            } else {
                                anchor = follow(anchor, ahead, target_scale);
                            }
                            anchor
                        }
                    };
                    active_segment = Some(segment.id);
                    Camera {
                        center,
                        scale: target_scale,
                    }
                    .clamped()
                }
            };

            if frame > 0 {
                step_to_rest(&mut x, target.center.x, spring, dt);
                step_to_rest(&mut y, target.center.y, spring, dt);
                step_to_rest(&mut scale, target.scale, spring, dt);
            }
            frames.push(
                Camera {
                    center: Vec2::new(x.value, y.value),
                    scale: scale.value,
                }
                .clamped(),
            );
        }

        CameraPath { rate, frames }
    }

    /// The camera at time `t` (seconds), interpolated between frames.
    pub fn at(&self, t: f64) -> Camera {
        let Some(&last) = self.frames.last() else {
            return Camera::IDENTITY;
        };
        let frame = (t.max(0.0) * self.rate as f64) as f32;
        let index = frame.floor() as usize;
        if index + 1 >= self.frames.len() {
            return last;
        }
        self.frames[index].lerp(self.frames[index + 1], frame - index as f32)
    }
}

/// Advances `spring` and lands it on `target` once it is close and nearly still.
fn step_to_rest(spring: &mut Spring, target: f32, params: &SpringParams, dt: f32) {
    spring.step(target, params, dt);
    if (spring.value - target).abs() < REST && (spring.velocity * dt).abs() < REST {
        *spring = Spring::at(target);
    }
}

/// Moves `anchor` just enough to keep `cursor` inside the dead zone.
fn follow(anchor: Vec2, cursor: Vec2, scale: f32) -> Vec2 {
    let slack = 0.5 / scale * FOLLOW_DEAD_ZONE;
    let pull = |anchor: f32, cursor: f32| {
        if cursor > anchor + slack {
            cursor - slack
        } else if cursor < anchor - slack {
            cursor + slack
        } else {
            anchor
        }
    };
    Vec2::new(pull(anchor.x, cursor.x), pull(anchor.y, cursor.y))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        cursor::{CursorTrack, Smoothing},
        zoom::ZoomOrigin,
    };

    fn segment(start: f64, end: f64, focus: ZoomFocus) -> ZoomSegment {
        ZoomSegment {
            id: 1,
            start,
            end,
            scale: 2.0,
            focus,
            origin: ZoomOrigin::Auto,
        }
    }

    #[test]
    fn clamping_keeps_the_viewport_on_the_surface() {
        let camera = Camera {
            center: Vec2::new(0.02, 0.99),
            scale: 4.0,
        }
        .clamped();
        let view = camera.viewport();
        assert!(view.x >= 0.0 && view.y >= 0.0);
        assert!(view.x + view.w <= 1.0 + 1e-6 && view.y + view.h <= 1.0 + 1e-6);
        assert_eq!(
            Camera {
                center: Vec2::ZERO,
                scale: 0.3
            }
            .clamped(),
            Camera::IDENTITY
        );
    }

    #[test]
    fn projection_maps_the_centre_to_the_middle_of_the_frame() {
        let camera = Camera {
            center: Vec2::new(0.3, 0.6),
            scale: 2.0,
        };
        assert_eq!(camera.project(camera.center), Vec2::CENTER);
        let view = camera.viewport();
        let top_left = camera.project(Vec2::new(view.x, view.y));
        assert!(top_left.x.abs() < 1e-6 && top_left.y.abs() < 1e-6);
    }

    #[test]
    fn camera_zooms_in_during_a_segment_and_back_out_after() {
        let point = Vec2::new(0.25, 0.25);
        let segments = [segment(2.0, 5.0, ZoomFocus::Fixed { point })];
        let path = CameraPath::build(
            10.0,
            &segments,
            &SmoothedCursor::resting(),
            &default_camera_spring(),
            60.0,
        );

        assert_eq!(path.at(1.0), Camera::IDENTITY);
        let zoomed = path.at(4.8);
        assert!((zoomed.scale - 2.0).abs() < 0.02, "scale {}", zoomed.scale);
        assert!(zoomed.center.distance(point) < 0.01);
        let after = path.at(9.5);
        assert!((after.scale - 1.0).abs() < 0.02);

        // Motion is continuous: no frame-to-frame jumps in scale.
        let biggest_jump = (0..600)
            .map(|i| (path.at((i + 1) as f64 / 60.0).scale - path.at(i as f64 / 60.0).scale).abs())
            .fold(0.0f32, f32::max);
        assert!(biggest_jump < 0.06, "jump {biggest_jump}");
    }

    #[test]
    fn camera_comes_back_exactly_to_rest_after_a_zoom() {
        let point = Vec2::new(0.3, 0.4);
        let segments = [segment(1.0, 3.0, ZoomFocus::Fixed { point })];
        let path = CameraPath::build(
            10.0,
            &segments,
            &SmoothedCursor::resting(),
            &default_camera_spring(),
            60.0,
        );
        // Once settled, every later frame is the rest camera, not a near miss.
        let settled = (180..600)
            .find(|&i| path.at(i as f64 / 60.0) == Camera::IDENTITY)
            .expect("the camera never settled");
        assert!(settled < 330, "settled only at frame {settled}");
        assert!((settled..600).all(|i| path.at(i as f64 / 60.0) == Camera::IDENTITY));
    }

    #[test]
    fn following_keeps_the_cursor_in_view() {
        // The cursor sweeps from the left edge to the right edge while zoomed.
        let mut track = CursorTrack::new();
        track.push_sample(0.0, Vec2::new(0.1, 0.5));
        track.push_sample(2.0, Vec2::new(0.1, 0.5));
        track.push_sample(6.0, Vec2::new(0.9, 0.5));
        track.push_sample(8.0, Vec2::new(0.9, 0.5));
        let cursor = track.smoothed(Smoothing::Smooth, 8.0, 60.0);

        let segments = [segment(1.0, 8.0, ZoomFocus::FollowCursor)];
        let path = CameraPath::build(8.0, &segments, &cursor, &default_camera_spring(), 60.0);

        for i in 150..470 {
            let t = i as f64 / 60.0;
            let on_screen = path.at(t).project(cursor.position_at(t));
            assert!(
                (0.0..=1.0).contains(&on_screen.x),
                "cursor left the frame at {t:.2}s: {on_screen:?}"
            );
        }
        // And the camera really did travel with it.
        assert!(path.at(7.5).center.x > 0.6);
    }
}
