//! Where in the selected take the studio is looking. The position is a frame index,
//! so stepping and seeking never drift, and the time read from it is always the start
//! of a real frame.
use super::timeline::TrimEdge;
use floe_capture::TakeInfo;

/// Keeps a time computed as `k / fps` on frame `k` despite rounding.
const TOLERANCE: f64 = 1e-6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Playhead {
    frame: u64,
    last: u64,
    fps: u32,
    duration: f64,
}

impl Playhead {
    /// A second in, or halfway through a shorter take: the first frames are often the
    /// countdown or a still desktop.
    pub fn open(info: TakeInfo) -> Self {
        let fps = info.fps.max(1);
        let duration = info.duration.max(0.);
        let frames = (duration * f64::from(fps) - TOLERANCE).ceil().max(1.);
        let mut playhead = Self {
            frame: 0,
            last: frames as u64 - 1,
            fps,
            duration,
        };
        playhead.seek((duration / 2.).min(1.));
        playhead
    }

    /// The frame the playhead is on; the studio works in seconds, the tests in frames.
    #[cfg(test)]
    pub fn frame(self) -> u64 {
        self.frame
    }

    /// Index of the last frame; `0` for a one-frame take.
    pub fn last(self) -> u64 {
        self.last
    }

    pub fn fps(self) -> u32 {
        self.fps
    }

    /// Start of the current frame, in seconds.
    pub fn time(self) -> f64 {
        self.frame as f64 / f64::from(self.fps)
    }

    /// Length of the take as recorded, in seconds.
    pub fn duration(self) -> f64 {
        self.duration
    }

    /// Go to `frame`, or the last frame past the end. Returns whether it moved.
    pub fn go(&mut self, frame: u64) -> bool {
        let frame = frame.min(self.last);
        let moved = frame != self.frame;
        self.frame = frame;
        moved
    }

    /// Go to the frame shown at `seconds`. Returns whether it moved.
    pub fn seek(&mut self, seconds: f64) -> bool {
        let frame = (seconds.max(0.) * f64::from(self.fps) + TOLERANCE).floor();
        self.go(frame as u64)
    }

    /// Move by `frames`, stopping at either end. Returns whether it moved.
    pub fn step(&mut self, frames: i64) -> bool {
        self.go(self.frame.saturating_add_signed(frames))
    }

    /// Keep to the frames of the kept `segments`: a segment has the frames from the one
    /// at its start up to the last that begins before its end. From a removed fragment go
    /// on to the next segment's first frame when moving `forward`, or back to the last
    /// frame before the fragment. Returns whether it moved.
    pub fn settle(&mut self, segments: &[(f64, f64)], forward: bool) -> bool {
        let position = |seconds: f64| seconds.max(0.) * f64::from(self.fps);
        let mut before = None;
        for &(start, end) in segments {
            let first = (position(start) + TOLERANCE).floor() as u64;
            let ends = (position(end) - TOLERANCE).ceil() as u64;
            let last = ends.saturating_sub(1).max(first);
            if self.frame <= last {
                let nearest = before.filter(|_| !forward).unwrap_or(first);
                return self.go(if self.frame < first {
                    nearest
                } else {
                    self.frame
                });
            }
            before = Some(last);
        }
        before.is_some_and(|last| self.go(last))
    }

    /// Go to the first or the last frame of the kept `segments`. An end of the trim that
    /// lies in a removed fragment keeps nothing there, so its frame is across the fragment.
    pub fn go_to_edge(&mut self, edge: TrimEdge, segments: &[(f64, f64)]) {
        self.go(match edge {
            TrimEdge::Start => 0,
            TrimEdge::End => self.last,
        });
        self.settle(segments, true);
    }
}

/// `m:ss.cc`, or `h:mm:ss.cc` from an hour. Hundredths, because frames up to 60 fps are
/// at least 1.67 hundredths apart, so the label changes on every frame step.
pub(super) fn timecode(seconds: f64) -> String {
    let cs = (seconds.max(0.) * 100. + TOLERANCE).floor() as u64;
    let (h, m, s, c) = (cs / 360_000, cs / 6000 % 60, cs / 100 % 60, cs % 100);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}.{c:02}")
    } else {
        format!("{m}:{s:02}.{c:02}")
    }
}

/// `m:ss`, or `h:mm:ss` from one hour, for live ticking clocks (recording elapsed
/// time and export time remaining).
pub(super) fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Compact human-readable duration (`4s`, `1m 45s`, `0.4s` below one second) so
/// lengths read apart from clock timestamps like `0:06.95`.
pub(super) fn duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0s".to_owned();
    }
    if seconds < 0.95 {
        return format!("{:.1}s", seconds.max(0.1));
    }
    let total = seconds.round() as u64;
    if total < 60 {
        return format!("{total}s");
    }
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    } else if s == 0 {
        format!("{m}m")
    } else {
        format!("{m}m {s}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lengths_read_like_a_clock() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(42), "0:42");
        assert_eq!(clock(605), "10:05");
        assert_eq!(clock(3725), "1:02:05");
    }

    #[test]
    fn durations_read_in_plain_units() {
        assert_eq!(duration(0.0), "0s");
        assert_eq!(duration(0.42), "0.4s");
        assert_eq!(duration(4.0), "4s");
        assert_eq!(duration(13.2), "13s");
        assert_eq!(duration(60.0), "1m");
        assert_eq!(duration(105.0), "1m 45s");
        assert_eq!(duration(3600.0), "1h");
        assert_eq!(duration(3725.0), "1h 2m");
    }

    fn take(duration: f64, fps: u32) -> Playhead {
        Playhead::open(TakeInfo { duration, fps })
    }

    #[test]
    fn a_take_opens_a_second_in_or_halfway_through_a_short_one() {
        assert_eq!(take(64.27, 60).frame(), 60);
        assert_eq!(take(1.0, 30).frame(), 15);
        assert_eq!(take(0.01, 60).frame(), 0);
    }

    #[test]
    fn the_last_frame_starts_before_the_take_ends() {
        assert_eq!(take(10., 60).last(), 599);
        assert_eq!(take(10.001, 60).last(), 600);
        assert_eq!(take(0., 60).last(), 0);
        assert_eq!(take(0.004, 60).last(), 0);
    }

    #[test]
    fn every_frame_reads_back_through_its_time() {
        let mut p = take(10., 60);
        for frame in 0..=p.last() {
            p.go(frame);
            let time = p.time();
            p.go(0);
            p.seek(time);
            assert_eq!(p.frame(), frame);
        }
    }

    #[test]
    fn steps_stop_at_either_end_and_report_movement() {
        let mut p = take(1., 30);
        assert!(p.step(-100));
        assert_eq!(p.frame(), 0);
        assert!(!p.step(-1));
        assert!(p.step(i64::from(p.fps())));
        assert_eq!(p.frame(), 29);
        assert!(!p.step(1));
        assert!(!p.go(u64::MAX));
        assert!(p.seek(0.5));
        assert_eq!(p.frame(), 15);
        assert!(!p.seek(0.51));
    }

    #[test]
    fn stepping_crosses_a_removed_fragment_in_both_directions() {
        let segments = [(0., 1.), (2., 3.)];
        let mut p = take(3., 30);
        let mut stepped = |from, frames| {
            p.go(from);
            p.step(frames);
            p.settle(&segments, frames > 0);
            p.frame()
        };
        assert_eq!(stepped(28, 1), 29);
        assert_eq!(stepped(29, 1), 60);
        assert_eq!(stepped(60, 1), 61);
        assert_eq!(stepped(61, -1), 60);
        assert_eq!(stepped(60, -1), 29);
        // A second at a time, and at both ends of the take.
        assert_eq!(stepped(15, 30), 60);
        assert_eq!(stepped(75, -30), 29);
        assert_eq!(stepped(89, 1), 89);
        assert_eq!(stepped(0, -1), 0);
    }

    #[test]
    fn every_kept_frame_is_reached_whatever_the_bounds() {
        for fps in [24, 30, 60] {
            for end in 1..40 {
                // Bounds a few milliseconds off the frame grid, as a drag leaves them.
                let cut = (1. + f64::from(end) * 0.013, 1.5 + f64::from(end) * 0.031);
                let segments = [(0.27, cut.0), (cut.1, 3.71)];
                let mut p = take(4., fps);
                let mut walk = |from, step| {
                    p.go(from);
                    p.settle(&segments, step > 0);
                    let mut frames = vec![p.frame()];
                    loop {
                        p.step(step);
                        p.settle(&segments, step > 0);
                        if frames.last() == Some(&p.frame()) {
                            return frames;
                        }
                        frames.push(p.frame());
                    }
                };
                let forward = walk(0, 1);
                let mut back = walk(u64::MAX, -1);
                back.reverse();
                assert_eq!(forward, back);
                // Only the removed fragment is stepped over.
                assert!(forward.windows(2).all(|w| w[0] < w[1]));
                assert_eq!(forward.windows(2).filter(|w| w[1] - w[0] > 1).count(), 1);
            }
        }
    }

    #[test]
    fn ending_the_clip_at_a_frame_goes_back_to_the_one_before_it() {
        let mut p = take(10., 30);
        p.go(150);
        assert!(p.settle(&[(0., p.time())], true), "a new still is due");
        assert_eq!(p.frame(), 149);
        // Starting the clip there keeps that frame, and the still with it.
        p.go(150);
        assert!(!p.settle(&[(p.time(), 10.)], true));
    }

    #[test]
    fn trimming_into_a_removed_fragment_shows_the_kept_frame_across_it() {
        let shown = |edge, start, end| {
            let scene = floe_core::Scene {
                cuts: vec![floe_core::CutRange { start: 2., end: 5. }],
                trim: Some(floe_core::Trim { start, end }),
                ..Default::default()
            };
            let mut p = take(10., 30);
            p.go_to_edge(edge, &scene.kept_segments(10.));
            p.time()
        };
        assert_eq!(shown(TrimEdge::Start, 3., 10.), 5.);
        assert_eq!(shown(TrimEdge::End, 0., 3.), 59. / 30.);
        // Outside the fragment the frame is the one at the edge itself.
        assert_eq!(shown(TrimEdge::Start, 6., 10.), 6.);
        assert_eq!(shown(TrimEdge::End, 0., 8.), 239. / 30.);
    }

    #[test]
    fn a_rate_of_zero_is_read_as_one_frame_a_second() {
        let p = take(3., 0);
        assert_eq!((p.fps(), p.last()), (1, 2));
    }

    #[test]
    fn timecodes_change_on_every_frame() {
        assert_eq!(timecode(0.), "0:00.00");
        assert_eq!(timecode(64.27), "1:04.27");
        assert_eq!(timecode(3723.5), "1:02:03.50");
        assert_eq!(timecode(-1.), "0:00.00");
        let p = take(10., 60);
        let labels: Vec<_> = (0..=p.last())
            .map(|f| timecode(f as f64 / f64::from(p.fps())))
            .collect();
        assert!(labels.windows(2).all(|w| w[0] != w[1]));
    }
}
