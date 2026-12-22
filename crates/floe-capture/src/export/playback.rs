//! Playback for the studio: the take decoded from a point in time and composed as
//! export composes it, frame by frame, at the size the studio shows it. Frames come
//! from a background thread through a short queue, so decoding runs only as far
//! ahead as the studio shows; dropping the [`Playback`] stops the decoder.
use super::*;
use std::{
    sync::mpsc::{self, Receiver, SyncSender, TryRecvError},
    thread,
};

/// Frames decoded ahead of the one on screen: enough to ride out an uneven frame
/// without holding much memory.
const AHEAD: usize = 2;

/// What [`Playback::next`] found.
#[derive(Debug)]
pub enum Next<T> {
    /// The next frame, in order.
    Frame(T),
    /// The next frame is still being decoded.
    Pending,
    /// Every frame up to the end of the take was delivered.
    Ended,
    /// Playback stopped on an error; no more frames follow.
    Failed(io::Error),
}

/// A take playing from one point. Frames arrive in order with their time in the take.
pub struct Playback<T> {
    frames: Receiver<io::Result<T>>,
}

impl<T: Send + 'static> Playback<T> {
    /// Play the take in `dir` from `from` seconds with `scene` applied, at most `max`
    /// pixels, composed as [`preview`] composes a single frame. `convert` runs on the
    /// playback thread for every frame, so the caller can prepare it for display off
    /// its own thread. Returns at once: the take is read and the decoder started in
    /// the background, and a failure arrives as [`Next::Failed`].
    pub fn start(
        dir: &Path,
        scene: &Scene,
        from: f64,
        max: (u32, u32),
        convert: impl FnMut(PreviewFrame) -> io::Result<T> + Send + 'static,
    ) -> Self {
        let (send, frames) = mpsc::sync_channel(AHEAD);
        let (dir, scene) = (dir.to_path_buf(), scene.clone());
        thread::spawn(move || {
            if let Err(e) = play(&dir, &scene, from, max, convert, &send) {
                let _ = send.send(Err(e));
            }
        });
        Self { frames }
    }

    /// The next frame if it is ready. Never blocks.
    pub fn next(&self) -> Next<T> {
        match self.frames.try_recv() {
            Ok(Ok(frame)) => Next::Frame(frame),
            Ok(Err(e)) => Next::Failed(e),
            Err(TryRecvError::Empty) => Next::Pending,
            Err(TryRecvError::Disconnected) => Next::Ended,
        }
    }
}

/// Decode and compose until the take ends or the [`Playback`] is dropped, which makes
/// `send` fail; the decoder is killed on the way out.
fn play<T>(
    dir: &Path,
    scene: &Scene,
    from: f64,
    max: (u32, u32),
    mut convert: impl FnMut(PreviewFrame) -> io::Result<T>,
    send: &SyncSender<io::Result<T>>,
) -> io::Result<()> {
    let take = Take::read(dir)?;
    let input = dir.join("source.mkv");
    let source = probe(&input)?;
    let (width, height) = render::output_size(source.w, source.h, Some(max));
    let (dw, dh) = render::decode_size(source.w, source.h, width, height, scene);
    let rate = take.frame_rate();
    let fps = f64::from(rate);
    // Playback walks only the kept clip segments, skipping trimmed ends and cut gaps.
    let segments = scene.kept_segments(source.duration);
    if segments.is_empty() {
        return Ok(());
    }
    let start = floe_core::snap_to_kept(&segments, from, true);
    let motion = Motion::new(
        &take.pointer,
        scene,
        source.duration,
        source.duration,
        fps as f32,
    );
    let layout = FrameLayout::new(width as usize, height as usize, scene)
        .with_source(dw as usize, dh as usize);
    let mut decoded = vec![0; dw as usize * dh as usize * 4];

    for (seg_start, seg_end) in segments {
        if seg_end <= start + 1e-6 {
            continue;
        }
        let seg_from = frame_time(seg_start.max(start), source.duration, fps);
        let seg_len = (seg_end - seg_from).max(0.0);
        if seg_len <= 1e-6 {
            continue;
        }
        let mut decoder = Process(
            program("ffmpeg")
                .args([
                    "-v",
                    "error",
                    "-nostdin",
                    "-ss",
                    &source.seek(seg_from),
                    "-t",
                    &format!("{seg_len:.6}"),
                    "-i",
                ])
                .arg(&input)
                .args([
                    "-map",
                    "0:v:0",
                    "-an",
                    "-vf",
                    &format!("setpts=PTS-STARTPTS,fps={rate},scale={dw}:{dh}:flags=area"),
                    "-pix_fmt",
                    "rgba",
                    "-threads",
                    "2",
                    "-f",
                    "rawvideo",
                    "pipe:1",
                ])
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()?,
        );
        let mut stdout = decoder.0.stdout.take().expect("stdout is piped");
        let mut delivered = 0u64;
        let ran_out = loop {
            let time = seg_from + delivered as f64 / fps;
            if time >= seg_end {
                break false;
            }
            if !read_frame(&mut stdout, &mut decoded)? {
                break true;
            }
            let mut rgba = vec![0; width as usize * height as usize * 4];
            layout.compose_frame(&decoded, &motion, time, scene.cursor.size, &mut rgba);
            let frame = convert(PreviewFrame {
                width,
                height,
                time,
                rgba,
            })?;
            if send.send(Ok(frame)).is_err() {
                return Ok(());
            }
            delivered += 1;
        };
        drop(stdout);
        // Stopping at the end of a segment may leave the decoder writing into a closed
        // pipe, so its status only matters when it ran out of frames by itself: a take
        // that cannot be read any further has failed, in whichever segment.
        if ran_out && !decoder.0.wait()?.success() {
            return Err(err("Could not play the take; the source is unchanged."));
        }
    }
    Ok(())
}

/// Fill `frame` from `input`. `false` at a clean end of the stream, where a partial
/// last frame is dropped.
fn read_frame(input: &mut impl Read, frame: &mut [u8]) -> io::Result<bool> {
    let mut filled = 0;
    while filled < frame.len() {
        match input.read(&mut frame[filled..]) {
            Ok(0) => return Ok(false),
            Ok(n) => filled += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::read_frame;

    #[test]
    fn frames_are_read_whole_and_a_partial_last_one_is_dropped() {
        let bytes: Vec<u8> = (0..10).collect();
        let mut input = &bytes[..];
        let mut frame = [0; 4];
        assert!(read_frame(&mut input, &mut frame).unwrap());
        assert_eq!(frame, [0, 1, 2, 3]);
        assert!(read_frame(&mut input, &mut frame).unwrap());
        assert_eq!(frame, [4, 5, 6, 7]);
        assert!(!read_frame(&mut input, &mut frame).unwrap());
    }
}
