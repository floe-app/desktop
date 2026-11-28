//! Live-only options. In particular, never apply small probe limits to existing takes.
use super::{err, program};
use std::{ffi::OsString, io, process::Command};

pub(super) enum Input {
    Gdi,
    AvFoundation,
    X11(OsString),
}

impl Input {
    pub(super) fn current() -> io::Result<Self> {
        Ok(if cfg!(windows) {
            Self::Gdi
        } else if cfg!(target_os = "macos") {
            Self::AvFoundation
        } else {
            Self::X11(std::env::var_os("DISPLAY").ok_or_else(|| err("No X11 display"))?)
        })
    }
}

// Pad odd edges first; neither path ever crops. Fit the entire virtual desktop in
// the box, including portrait/ultrawide layouts. Normalized pointer coordinates
// continue to refer to the whole frame, not just the top-left monitor.
const PAD: &str = "pad=ceil(iw/2)*2:ceil(ih/2)*2";
const FIT: &str = "pad=ceil(iw/2)*2:ceil(ih/2)*2,scale=w='min(iw,1920)':h='min(ih,1080)':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=bilinear,setsar=1";

pub(super) fn command(input: &Input, native: bool) -> Command {
    let mut cmd = program("ffmpeg");
    cmd.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-n",
        "-nostats",
        "-stats_period",
        "0.05",
        "-progress",
        "pipe:1",
        "-filter_threads",
        "2",
    ]);
    if !matches!(input, Input::AvFoundation) {
        // Known fixed-rate desktop device: keep the first packet (GDI needs its
        // BMP header), but don't buffer a stream's worth of frames to guess FPS.
        cmd.args([
            "-probesize",
            "32",
            "-analyzeduration",
            "1",
            "-fpsprobesize",
            "0",
            "-threads",
            "1",
        ]);
    }
    match input {
        // Setting -video_size here would select a REGION. Let gdigrab open its
        // default virtual rectangle (possibly a negative X/Y); resize downstream.
        Input::Gdi => cmd.args([
            "-f",
            "gdigrab",
            "-framerate",
            "30",
            "-draw_mouse",
            "0",
            "-i",
            "desktop",
        ]),
        Input::X11(display) => cmd
            .args([
                "-f",
                "x11grab",
                "-framerate",
                "30",
                "-draw_mouse",
                "1",
                "-i",
            ])
            .arg(display),
        Input::AvFoundation => cmd.args([
            "-f",
            "avfoundation",
            "-capture_cursor",
            "1",
            "-framerate",
            "30",
            "-i",
            "Capture screen 0:none",
        ]),
    };
    cmd.args([
        "-an",
        "-vf",
        if native { PAD } else { FIT },
        "-c:v",
        "libx264",
        "-preset",
        "ultrafast",
        "-tune",
        "zerolatency",
        "-crf",
        "17",
        "-pix_fmt",
        "yuv420p",
        "-threads",
        "2",
    ]);
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn resize_only_after_opening_the_full_device() {
        for (input, device, cursor) in [
            (Input::Gdi, "desktop", "0"),
            (Input::X11(":97".into()), ":97", "1"),
        ] {
            for native in [false, true] {
                let cmd = command(&input, native);
                let args: Vec<_> = cmd.get_args().map(|s| s.to_str().unwrap()).collect();
                let index = args.iter().position(|&s| s == "-i").unwrap();
                let (before, after) = args.split_at(index);
                assert_eq!(after[1], device);
                assert!(before.windows(2).any(|a| a == ["-draw_mouse", cursor]));
                assert!(before.windows(2).any(|a| a == ["-fpsprobesize", "0"]));
                assert!(
                    !before
                        .iter()
                        .any(|s| ["-video_size", "-offset_x", "-offset_y", "-vf"].contains(s))
                );
                assert!(
                    after
                        .windows(2)
                        .any(|a| a == ["-vf", if native { PAD } else { FIT }])
                );
            }
        }
    }

    #[test]
    fn ffmpeg_fits_the_far_corner_instead_of_selecting_a_capture_region() {
        // Use a packed RGB fixture so odd source dimensions aren't truncated
        // before our filter sees them. No display or personal content involved.
        for (src, filter, w, h) in [
            ("3840x1080", FIT, 1920, 540),
            ("1200x2400", FIT, 540, 1080),
            ("321x181", FIT, 322, 182),
            ("2560x720", PAD, 2560, 720),
        ] {
            let image = program("ffmpeg").args([
                "-nostdin", "-v", "error", "-filter_threads", "2", "-f", "lavfi", "-i",
                &format!("testsrc=s={src},drawbox=c=black:t=fill,drawbox=x=iw-32:y=ih-32:w=32:h=32:c=white:t=fill"),
                "-vf", filter, "-frames:v", "1", "-c:v", "pgm", "-threads", "1", "-f", "image2pipe", "pipe:1",
            ]).output().expect("CI requires FFmpeg");
            assert!(
                image.status.success(),
                "{}",
                String::from_utf8_lossy(&image.stderr)
            );
            let header = format!("P5\n{w} {h}\n255\n");
            let pixels = image
                .stdout
                .strip_prefix(header.as_bytes())
                .expect("scaled PGM header");
            assert_eq!(pixels.len(), w * h);
            assert!(
                pixels[0] < 20 && pixels[(h - 3) * w + w - 3] > 235,
                "lost far corner of {src}"
            );
        }
    }
}
