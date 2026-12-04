//! Where in the selected take the studio is looking. The position is a frame index,
//! so stepping and seeking never drift, and the time read from it is always the start
//! of a real frame.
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

#[cfg(test)]
mod tests {
    use super::*;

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
