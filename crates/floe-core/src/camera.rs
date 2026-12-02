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

/// Viewport edge distance (surface units, about 10 px on a 1080p frame) from a
/// target that has stopped moving at which the camera leaves the spring and
/// finishes on a curve that lands exactly. A critically damped spring covers
/// that last stretch on a long exponential tail: half a second or more of
/// sub-pixel creep, during which every frame is resampled at a slowly
/// sweeping fractional offset and fine detail visibly pulses soft and sharp.
const FINISH_DISTANCE: f32 = 5e-3;

/// Bounds (seconds) on the length of that final approach.
const FINISH_MIN: f32 = 0.05;
const FINISH_MAX: f32 = 0.4;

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
        // The final approach in progress, and what the previous frame saw, so
        // the closing speed and a moving target can be detected.
        let mut finish: Option<Finish> = None;
        let mut last_target: Option<Camera> = None;
        let mut last_gap = 0.0f32;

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
                let goal = [target.center.x, target.center.y, target.scale];
                let mut axes = [&mut x, &mut y, &mut scale];
                match &mut finish {
                    Some(f) if f.target == target => {
                        f.elapsed += dt;
                        let u = (f.elapsed / f.duration).min(1.0);
                        for (i, axis) in axes.iter_mut().enumerate() {
                            let (value, slope) = hermite(f.from[i], f.slope[i], goal[i], u);
                            axis.value = value;
                            axis.velocity = slope / f.duration;
                        }
                        if u >= 1.0 {
                            for (i, axis) in axes.iter_mut().enumerate() {
                                **axis = Spring::at(goal[i]);
                            }
                            finish = None;
                        }
                    }
                    _ => {
                        // No finish yet, or the target moved during one: the
                        // spring carries on from the current value and
                        // velocity, so the motion stays continuous.
                        finish = None;
                        for (i, axis) in axes.iter_mut().enumerate() {
                            axis.step(goal[i], spring, dt);
                        }
                        let now = Camera {
                            center: Vec2::new(axes[0].value, axes[1].value),
                            scale: axes[2].value,
                        }
                        .clamped();
                        let gap = edge_gap(now, target);
                        if gap > 0.0 && gap < FINISH_DISTANCE && last_target == Some(target) {
                            // How fast the gap closed over the last frame. The
                            // finish lasts long enough to decelerate evenly
                            // from that speed (a quadratic ease-out).
                            let closing = (last_gap - gap) / dt;
                            if closing > 0.0 {
                                let duration = (2.0 * gap / closing).clamp(FINISH_MIN, FINISH_MAX);
                                finish = Some(Finish {
                                    from: [axes[0].value, axes[1].value, axes[2].value],
                                    slope: [
                                        axes[0].velocity * duration,
                                        axes[1].velocity * duration,
                                        axes[2].velocity * duration,
                                    ],
                                    target,
                                    duration,
                                    elapsed: 0.0,
                                });
                            }
                        }
                        last_gap = gap;
                    }
                }
            }
            last_target = Some(target);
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

/// The last stretch of a camera move: x, y and scale follow cubic curves that
/// start at the spring's position and velocity and land on `target` at rest
/// after `duration` seconds, all at the same moment.
#[derive(Clone, Copy, Debug)]
struct Finish {
    /// x, y and scale when the finish started.
    from: [f32; 3],
    /// Starting velocities scaled by `duration` (Hermite tangents).
    slope: [f32; 3],
    target: Camera,
    duration: f32,
    elapsed: f32,
}

/// Largest distance between the matching edges of two viewports (surface units).
fn edge_gap(a: Camera, b: Camera) -> f32 {
    let (va, vb) = (a.viewport(), b.viewport());
    (va.x - vb.x)
        .abs()
        .max((va.y - vb.y).abs())
        .max((va.x + va.w - vb.x - vb.w).abs())
        .max((va.y + va.h - vb.y - vb.h).abs())
}

/// Cubic Hermite curve from `p0` (tangent `m0`) to `p1` (tangent 0) at
/// `u` in `0..=1`. Returns the value and its derivative with respect to `u`.
fn hermite(p0: f32, m0: f32, p1: f32, u: f32) -> (f32, f32) {
    let (u2, u3) = (u * u, u * u * u);
    let value = (2. * u3 - 3. * u2 + 1.) * p0 + (u3 - 2. * u2 + u) * m0 + (-2. * u3 + 3. * u2) * p1;
    let slope = (6. * u2 - 6. * u) * p0 + (3. * u2 - 4. * u + 1.) * m0 + (-6. * u2 + 6. * u) * p1;
    (value, slope)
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
    fn zoom_out_lands_without_a_long_sub_pixel_creep() {
        // The export resamples every frame that is not exactly at rest, so the
        // stretch where the camera is nearly still but not yet at rest must be
        // short, and the camera must decelerate into rest instead of popping.
        let point = Vec2::new(0.3, 0.4);
        let segments = [segment(0.0, 0.5, ZoomFocus::Fixed { point })];
        let path = CameraPath::build(
            6.0,
            &segments,
            &SmoothedCursor::resting(),
            &default_camera_spring(),
            60.0,
        );
        let frames: Vec<Camera> = (0..360).map(|i| path.at(i as f64 / 60.0)).collect();
        // Edge drift from rest in 1080p pixels.
        let drift = |c: Camera| edge_gap(c, Camera::IDENTITY) * 1920.0;
        let rest = (31..360)
            .find(|&i| frames[i] == Camera::IDENTITY)
            .expect("the camera never came to rest");
        let near = (31..360)
            .find(|&i| drift(frames[i]) < 4.0)
            .expect("the camera never got close");
        assert!(
            rest - near <= 20,
            "{} frames between 4 px from rest and rest",
            rest - near
        );
        assert!((rest..360).all(|i| frames[i] == Camera::IDENTITY));
        // Speed never jumps up on the way in: each frame moves no further than
        // the one before it (plus rounding), right up to the landing.
        let steps: Vec<f32> = (near.saturating_sub(10)..rest)
            .map(|i| (drift(frames[i]) - drift(frames[i + 1])).abs())
            .collect();
        for pair in steps.windows(2) {
            assert!(pair[1] <= pair[0] + 0.02, "speed jumped: {steps:?}");
        }
    }

    #[test]
    fn a_target_that_moves_during_the_finish_hands_back_to_the_spring() {
        // Two segments back to back with different focus points: the second
        // starts while the camera is finishing its move to the first.
        let mut first = segment(
            0.0,
            1.25,
            ZoomFocus::Fixed {
                point: Vec2::new(0.3, 0.3),
            },
        );
        first.id = 1;
        let mut second = segment(
            1.25,
            4.0,
            ZoomFocus::Fixed {
                point: Vec2::new(0.7, 0.7),
            },
        );
        second.id = 2;
        let path = CameraPath::build(
            4.0,
            &[first, second],
            &SmoothedCursor::resting(),
            &default_camera_spring(),
            60.0,
        );
        // Velocity stays continuous through the hand-over: the per-frame step
        // changes by no more than the spring's own acceleration allows.
        let steps: Vec<Vec2> = (0..240)
            .map(|i| path.at((i + 1) as f64 / 60.0).center - path.at(i as f64 / 60.0).center)
            .collect();
        let biggest_change = steps
            .windows(2)
            .map(|pair| pair[1].distance(pair[0]))
            .fold(0.0f32, f32::max);
        assert!(
            biggest_change < 0.01,
            "velocity jumped by {biggest_change} per frame"
        );
        assert!(path.at(3.9).center.distance(Vec2::new(0.7, 0.7)) < 1e-3);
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
