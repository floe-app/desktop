//! A single real frame for the studio, composed as export would compose it. This does
//! not write a file or start a capture.
use super::*;

pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    pub time: f64,
    pub rgba: Vec<u8>,
}

/// The frame shown at `at` seconds into the take in `dir`, with `scene` applied, at
/// most `max` pixels: the studio asks for the size it shows the frame at, so the frame
/// is resampled once, as export does, and never scaled again on screen. Times outside
/// the take land on its first or last frame; `PreviewFrame::time` is the start of the
/// frame that was decoded.
pub fn preview(dir: &Path, scene: &Scene, at: f64, max: (u32, u32)) -> io::Result<PreviewFrame> {
    let take = Take::read(dir)?;
    let input = dir.join("source.mkv");
    let source = probe(&input)?;
    let (width, height) = render::output_size(source.w, source.h, Some(max));
    // Decode as export does: larger than the frame when zoom is on, so a zoomed still
    // shows source detail instead of an upscaled copy of a downscaled frame.
    let (dw, dh) = render::decode_size(source.w, source.h, width, height, scene);
    // Unlike a thumbnail of the raw source, this shows the exported crop and pointer.
    let fps = take.frame_rate() as f64;
    let time = frame_time(at, source.duration, fps);
    let result = program("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-ss",
            &format!("{time:.6}"),
            "-i",
        ])
        .arg(input)
        .args([
            "-an",
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={dw}:{dh}:flags=area"),
            "-pix_fmt",
            "rgba",
            "-threads",
            "2",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()?;
    if !result.status.success() || result.stdout.len() != dw as usize * dh as usize * 4 {
        return Err(err(
            "Could not decode a preview frame; the source is unchanged.",
        ));
    }
    let motion = Motion::new(&take.pointer, scene, source.duration, time, fps as f32);
    let mut rgba = vec![0; width as usize * height as usize * 4];
    FrameLayout::new(width as usize, height as usize, scene)
        .with_source(dw as usize, dh as usize)
        .compose(
            &result.stdout,
            motion.camera(time),
            motion.cursor(time),
            scene.cursor.size,
            &mut rgba,
        );
    Ok(PreviewFrame {
        width,
        height,
        time,
        rgba,
    })
}

/// Start of the frame shown at `at`: frame `k` covers `[k / fps, (k + 1) / fps)`, and
/// the last frame is the one that starts before `duration` ends. The tolerance keeps a
/// time computed as `k / fps` on frame `k` despite rounding.
pub(super) fn frame_time(at: f64, duration: f64, fps: f64) -> f64 {
    const TOLERANCE: f64 = 1e-6;
    let last = ((duration * fps - TOLERANCE).ceil() - 1.).max(0.);
    let frame = (at.max(0.) * fps + TOLERANCE).floor().min(last);
    frame / fps
}

/// A frame of the raw source in the take in `dir`, at most `max` pixels, for the take
/// list: no look, crop or pointer, since at thumbnail size the plain screen is what
/// tells takes apart. Taken a second in, or halfway through a shorter take, past the
/// first frames that often show the recording starting.
pub fn thumbnail(dir: &Path, max: (u32, u32)) -> io::Result<PreviewFrame> {
    let input = dir.join("source.mkv");
    let source = probe(&input)?;
    let (width, height) = render::output_size(source.w, source.h, Some(max));
    let time = (source.duration / 2.).clamp(0., 1.);
    let result = program("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-ss",
            &format!("{time:.6}"),
            "-i",
        ])
        .arg(input)
        .args([
            "-an",
            "-frames:v",
            "1",
            "-vf",
            &format!("scale={width}:{height}:flags=area"),
            "-pix_fmt",
            "rgba",
            "-threads",
            "1",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()?;
    if !result.status.success() || result.stdout.len() != width as usize * height as usize * 4 {
        return Err(err(
            "Could not decode a thumbnail; the source is unchanged.",
        ));
    }
    Ok(PreviewFrame {
        width,
        height,
        time,
        rgba: result.stdout,
    })
}

#[cfg(test)]
mod tests {
    use super::frame_time;

    #[test]
    fn a_frame_time_lands_on_that_frame() {
        for k in 0..600 {
            let at = k as f64 / 60.;
            assert_eq!(frame_time(at, 10., 60.), at, "frame {k}");
        }
    }

    #[test]
    fn times_between_frames_show_the_frame_that_started() {
        assert_eq!(frame_time(0.999, 10., 60.), 59. / 60.);
        assert_eq!(frame_time(1.0 + 0.5 / 60., 10., 60.), 1.);
    }

    #[test]
    fn times_outside_the_take_land_on_its_ends() {
        assert_eq!(frame_time(-3., 10., 60.), 0.);
        assert_eq!(frame_time(99., 10., 60.), 599. / 60.);
        assert_eq!(frame_time(10., 10., 60.), 599. / 60.);
        // A take shorter than a frame still has its one frame.
        assert_eq!(frame_time(5., 0.004, 60.), 0.);
        assert_eq!(frame_time(5., 0., 30.), 0.);
    }
}
