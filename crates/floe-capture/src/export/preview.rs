//! A single real frame for the studio. This does not write a file or start a capture.
use super::*;

pub struct PreviewFrame {
    pub width: u32,
    pub height: u32,
    pub time: f64,
    pub rgba: Vec<u8>,
}

pub fn preview(dir: &Path, scene: &Scene) -> io::Result<PreviewFrame> {
    let take = Take::read(dir)?;
    let input = dir.join("source.mkv");
    let source = probe(&input)?;
    let (width, height) = render::output_size(source.w, source.h, Some((960, 540)));
    // Use a bounded, frame-aligned point early in the take (including one-frame takes).
    // Unlike a thumbnail of the raw source, this shows the exported crop and pointer.
    let fps = take.frame_rate() as f64;
    let time = ((source.duration / 2.).min(1.) * fps).floor() / fps;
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
            &format!("scale={width}:{height}"),
            "-pix_fmt",
            "rgba",
            "-threads",
            "2",
            "-f",
            "rawvideo",
            "pipe:1",
        ])
        .output()?;
    let bytes = width as usize * height as usize * 4;
    if !result.status.success() || result.stdout.len() != bytes {
        return Err(err(
            "Could not decode a preview frame; the source is unchanged.",
        ));
    }
    let motion = Motion::new(&take.pointer, scene, source.duration, time, fps as f32);
    let mut rgba = vec![0; bytes];
    FrameLayout::new(width as usize, height as usize, scene).compose(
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
