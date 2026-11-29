//! Drain FFmpeg's sparse key=value progress blocks without allocating per line or
//! sharing a mutable stats object with the recorder. Only the first clock wakes it.
use std::{
    io::{self, BufRead},
    time::{Duration, Instant},
};

#[derive(Clone, Copy)]
pub(super) struct FirstReport {
    pub at: Instant,
    pub media: Duration,
}
impl FirstReport {
    pub fn origin(self, start: Instant) -> Instant {
        self.at.checked_sub(self.media).unwrap_or(start).max(start)
    }
}

#[derive(Default)]
pub(super) struct Totals {
    pub first: Option<FirstReport>,
    pub frames: Option<u64>,
    pub dup: Option<u64>,
    pub drop: Option<u64>,
    pub speed: Option<String>,
}

pub(super) fn read(
    mut reader: impl BufRead,
    notify: impl FnOnce(FirstReport),
) -> io::Result<Totals> {
    let mut notify = Some(notify);
    let mut line = String::new();
    let mut totals = Totals::default();
    let (mut frame, mut media) = (None, None);
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let Some((key, value)) = line.trim_end().split_once('=') else {
            continue;
        };
        match key {
            "frame" => {
                frame = value.trim().parse().ok();
                totals.frames = frame;
            }
            "dup_frames" => totals.dup = value.parse().ok(),
            "drop_frames" => totals.drop = value.parse().ok(),
            "speed" => totals.speed = Some(value.trim().chars().take(24).collect()),
            "out_time_us" => media = value.parse().ok().map(Duration::from_micros),
            "progress" => {
                // PTS zero is a real first frame; N/A, negative timestamps and
                // frame=0 aren't. Never combine fields from two progress blocks.
                if frame.is_some_and(|n| n > 0)
                    && let Some(media) = media
                    && let Some(f) = notify.take()
                {
                    let first = FirstReport {
                        at: Instant::now(),
                        media,
                    };
                    totals.first = Some(first);
                    f(first);
                }
                (frame, media) = (None, None);
            }
            _ => (),
        }
    }
    Ok(totals)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_complete_clock_starts_recording_including_pts_zero() {
        let input = b"frame=0\nout_time_us=1\nprogress=continue\nframe=1\nout_time_us=N/A\nprogress=continue\nout_time_us=900\nprogress=continue\nframe=2\nout_time_us=0\r\nprogress=continue\r\nframe=31\nout_time_us=1000000\ndup_frames=2\ndrop_frames=3\nprogress=end\n";
        let mut called = false;
        let totals = read(&input[..], |r| {
            called = true;
            assert_eq!(r.media, Duration::ZERO);
        })
        .unwrap();
        assert!(called);
        assert_eq!(
            (totals.frames, totals.dup, totals.drop),
            (Some(31), Some(2), Some(3))
        );
    }

    #[test]
    fn media_clock_does_not_precede_spawn() {
        let start = Instant::now();
        assert_eq!(
            FirstReport {
                at: start,
                media: Duration::from_secs(1)
            }
            .origin(start),
            start
        );
    }
}
