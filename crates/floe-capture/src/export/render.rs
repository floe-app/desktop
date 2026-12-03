use super::*;
use crate::{
    settings::Settings,
    take::{ReadError, fresh_dir},
};
use std::time::{Duration, Instant};

struct JobLog {
    decode: fs::File,
    render: fs::File,
    decoded: u64,
    submitted: u64,
    stage: &'static str,
    compose_time: Duration,
}
impl JobLog {
    fn open(job: &Path) -> io::Result<Self> {
        let open = |name| {
            fs::File::options()
                .create_new(true)
                .append(true)
                .open(job.join(name))
        };
        let mut decode = open("decode.log")?;
        let mut render = open("render.log")?;
        writeln!(
            decode,
            "floe decode: source=source.mkv stream=v:0 format=rgba"
        )?;
        writeln!(
            render,
            "floe render: output=Floe.mp4 codec=libx264 format=yuv420p"
        )?;
        Ok(Self {
            decode,
            render,
            decoded: 0,
            submitted: 0,
            stage: "metadata",
            compose_time: Duration::ZERO,
        })
    }

    fn finish(&mut self, result: &io::Result<PathBuf>, start: Instant) -> io::Result<()> {
        let outcome = match result {
            Ok(_) => "export_status=success".to_owned(),
            Err(e) => format!("export_status=failed stage={} error={e}", self.stage),
        };
        let elapsed = start.elapsed().as_millis();
        let dec = writeln!(
            self.decode,
            "floe decode: {outcome} frames_decoded={} export_elapsed_ms={elapsed}",
            self.decoded
        );
        let enc = writeln!(
            self.render,
            "floe render: {outcome} frames_submitted={} compose_ms={} export_elapsed_ms={elapsed}",
            self.submitted,
            self.compose_time.as_millis()
        );
        dec.and(enc)
    }
}

/// Render a new MP4. A new exclusive directory and rename mean a failed or
/// concurrent render never truncates an existing export. The raw source is never changed.
/// Size and quality come from `settings`; the frame rate is the one the take was recorded at.
pub fn export(
    dir: &Path,
    override_scene: Option<Scene>,
    settings: &Settings,
) -> io::Result<PathBuf> {
    // Do not let fresh_dir create an absent take just to log the error.
    if !fs::metadata(dir)?.is_dir() {
        return Err(err("Take must be a directory"));
    }
    let start = Instant::now();
    let job = fresh_dir(&dir.join("renders"))?;
    let mut log = JobLog::open(&job)?;
    let result = render(dir, &job, override_scene, settings, &mut log);
    let logged = log.finish(&result, start);
    let output = result.map_err(|e| err(format!("{e}. Inspect {}", job.display())))?;
    logged.map_err(|e| {
        err(format!(
            "Export completed, but could not finalize logs: {e}"
        ))
    })?;
    Ok(output)
}

fn render(
    dir: &Path,
    job: &Path,
    override_scene: Option<Scene>,
    settings: &Settings,
    log: &mut JobLog,
) -> io::Result<PathBuf> {
    let take = Take::read(dir).map_err(|e| match e {
        ReadError::Open(e) => err(format!("Opening take.json: {e}")),
        ReadError::Parse(e) => err(format!(
            "Invalid take.json at line {}, column {}",
            e.line(),
            e.column()
        )),
        unsupported => unsupported.into(),
    })?;
    let rate = take.frame_rate();
    let scene = override_scene.unwrap_or(take.scene);
    let input = dir.join("source.mkv");
    log.stage = "probe";
    let start = Instant::now();
    let probed = probe_with_log(&input, Some(&log.decode));
    writeln!(
        log.decode,
        "floe decode: probe_ms={}",
        start.elapsed().as_millis()
    )?;
    let src = probed?;
    let (w, h) = output_size(src.w, src.h, settings.resolution.bounds());
    let dims = format!("{w}x{h}");
    let fps = rate as f32;
    let (crf, preset) = settings.quality.export_crf();
    let expected = (src.duration * fps as f64).round() as u64;
    writeln!(
        log.decode,
        "floe decode: input_size={}x{} duration_s={:.6} output_size={dims} expected_frames_approx={expected}",
        src.w, src.h, src.duration
    )?;
    writeln!(
        log.render,
        "floe render: size={dims} fps={rate} preset={preset} crf={crf} audio={} expected_frames_approx={expected}",
        src.audio
    )?;
    let motion = Motion::new(&take.pointer, &scene, src.duration, src.duration, fps);
    let (dw, dh) = decode_size(src.w, src.h, w, h, &scene);
    writeln!(log.decode, "floe decode: decode_size={dw}x{dh}")?;
    let layout =
        FrameLayout::new(w as usize, h as usize, &scene).with_source(dw as usize, dh as usize);
    log.stage = "start_decoder";
    let partial = job.join("render.partial.mp4");
    let mut decode = Process(
        program("ffmpeg")
            .args(["-v", "error", "-xerror", "-nostdin", "-i"])
            .current_dir(dir)
            .arg("source.mkv")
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
            .stderr(log.decode.try_clone()?)
            .spawn()?,
    );
    log.stage = "start_encoder";
    let mut encoder = program("ffmpeg");
    encoder
        .args(["-v", "error", "-n", "-f", "rawvideo", "-pix_fmt", "rgba"])
        .args(["-video_size", &dims, "-framerate", &rate.to_string()])
        .args(["-i", "pipe:0"]);
    if src.audio {
        // The microphone track is re-encoded from the untouched source next to the take.
        encoder
            .args(["-i", "../../source.mkv", "-map", "0:v:0", "-map", "1:a:0"])
            .args(["-c:a", "aac", "-b:a", "160k"]);
    } else {
        encoder.arg("-an");
    }
    let mut encode = Process(
        encoder
            .args(["-c:v", "libx264", "-threads", "4", "-preset", preset])
            .args(["-crf", &crf.to_string(), "-pix_fmt", "yuv420p"])
            .args(["-movflags", "+faststart"])
            .current_dir(job)
            .arg("render.partial.mp4")
            .stdin(Stdio::piped())
            .stderr(log.render.try_clone()?)
            .spawn()?,
    );
    let mut frames = BufReader::new(decode.0.stdout.take().unwrap());
    let mut sink = encode.0.stdin.take().unwrap();
    let mut frame = vec![0; dw as usize * dh as usize * 4];
    let mut out = vec![0; w as usize * h as usize * 4];
    log.stage = "stream";
    while next_frame(&mut frames, &mut frame)? {
        let t = log.decoded as f64 / fps as f64;
        log.decoded += 1;
        let start = Instant::now();
        layout.compose(
            &frame,
            motion.camera(t),
            motion.cursor(t),
            scene.cursor.size,
            &mut out,
        );
        log.compose_time += start.elapsed();
        sink.write_all(&out)
            .map_err(|e| err(format!("Writing frame to encoder: {e}")))?;
        log.submitted += 1;
    }
    drop(sink);
    log.stage = "check_processes";
    let decoded = decode.0.wait()?;
    let encoded = encode.0.wait()?;
    writeln!(log.decode, "floe decode: ffmpeg {decoded}")?;
    writeln!(log.render, "floe render: ffmpeg {encoded}")?;
    if !decoded.success() || !encoded.success() {
        return Err(err(format!("Decoder {decoded}; encoder {encoded}")));
    }
    log.stage = "validate_frames";
    // The Matroska demuxer can report premature EOF yet return success. The
    // constant-rate conversion should span the probed video duration (one frame
    // of tolerance for timestamp rounding), whether or not there is audio.
    let count = log.decoded;
    if count == 0 || count.abs_diff(expected) > 1 {
        return Err(err(format!(
            "Incomplete export: decoded {count} frames, expected about {expected}"
        )));
    }
    log.stage = "publish";
    let result = job.join("Floe.mp4");
    fs::rename(partial, &result)?;
    Ok(result)
}

/// Read the next raw frame into `frame`, or return `false` at the end of the stream.
/// A signal that interrupts the read is retried, as `read_exact` already does.
pub(super) fn next_frame(frames: &mut impl Read, frame: &mut [u8]) -> io::Result<bool> {
    loop {
        match frames.read(&mut frame[..1]) {
            Ok(0) => return Ok(false),
            Ok(_) => break,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    frames
        .read_exact(&mut frame[1..])
        .map_err(|e| err(format!("Incomplete raw frame: {e}")))?;
    Ok(true)
}

/// Size to decode the source at for an `w`×`h` export. With zoom on, zoomed frames
/// need up to `scale` times the output resolution to show real source detail;
/// decoding at the output size would upscale an already downscaled frame. Never
/// larger than the source, and the output size when zoom is off.
pub(super) fn decode_size(sw: u32, sh: u32, w: u32, h: u32, scene: &Scene) -> (u32, u32) {
    let zoom = if scene.zoom.enabled {
        scene.zoom.scale.clamp(1., 4.)
    } else {
        1.
    };
    let fit = |out: u32, src: u32| ((out as f32 * zoom).ceil() as u32).clamp(out, src.max(out));
    (fit(w, sw), fit(h, sh))
}

/// Fit the source inside `bounds` (never upscale) with even dimensions for yuv420p.
pub(super) fn output_size(w: u32, h: u32, bounds: Option<(u32, u32)>) -> (u32, u32) {
    let ratio = bounds.map_or(1., |(bw, bh)| {
        (bw as f32 / w as f32).min(bh as f32 / h as f32).min(1.)
    });
    let even = |n: u32| (((n as f32 * ratio).floor() as u32 / 2) * 2).max(2);
    (even(w), even(h))
}
