use super::*;
use crate::fresh_dir;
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
            "floe decode: source=source.mkv stream=v:0 format=rgba fps=30"
        )?;
        writeln!(
            render,
            "floe render: output=Floe.mp4 codec=libx264 format=yuv420p fps=30 preset=veryfast crf=18"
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
pub fn export(dir: &Path, override_scene: Option<Scene>) -> io::Result<PathBuf> {
    // Do not let fresh_dir create an absent take just to log the error.
    if !fs::metadata(dir)?.is_dir() {
        return Err(err("Take must be a directory"));
    }
    let start = Instant::now();
    let job = fresh_dir(&dir.join("renders"))?;
    let mut log = JobLog::open(&job)?;
    let result = render(dir, &job, override_scene, &mut log);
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
    log: &mut JobLog,
) -> io::Result<PathBuf> {
    let file = fs::File::open(dir.join("take.json"))
        .map_err(|e| err(format!("Opening take.json: {e}")))?;
    let take: Take = serde_json::from_reader(file).map_err(|e| {
        err(format!(
            "Invalid take.json at line {}, column {}",
            e.line(),
            e.column()
        ))
    })?;
    if take.version != 1 {
        return Err(err("Unsupported take format"));
    }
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
    let ratio = (1280. / src.w as f32).min(720. / src.h as f32).min(1.);
    let even = |n: u32| (((n as f32 * ratio).floor() as u32 / 2) * 2).max(2);
    let (w, h) = (even(src.w), even(src.h));
    let dims = format!("{w}x{h}");
    let fps = 30.;
    let expected = (src.duration * fps as f64).round() as u64;
    writeln!(
        log.decode,
        "floe decode: input_size={}x{} duration_s={:.6} output_size={dims} expected_frames_approx={expected}",
        src.w, src.h, src.duration
    )?;
    writeln!(
        log.render,
        "floe render: size={dims} expected_frames_approx={expected}"
    )?;
    let cursor = take
        .pointer
        .smoothed(scene.cursor.smoothing, src.duration, fps);
    let seg = auto_zoom_segments(&take.pointer, &scene.zoom, src.duration, 1);
    let camera = CameraPath::build(src.duration, &seg, &cursor, &default_camera_spring(), fps);
    let draw_cursor = !take.pointer.is_empty();
    let layout = FrameLayout::new(w as usize, h as usize, &scene);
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
                &format!("fps=30,scale={w}:{h}"),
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
    let mut encode = Process(
        program("ffmpeg")
            .args([
                "-v",
                "error",
                "-n",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-video_size",
                &dims,
                "-framerate",
                "30",
                "-i",
                "pipe:0",
                "-an",
                "-c:v",
                "libx264",
                "-threads",
                "4",
                "-preset",
                "veryfast",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ])
            .current_dir(job)
            .arg("render.partial.mp4")
            .stdin(Stdio::piped())
            .stderr(log.render.try_clone()?)
            .spawn()?,
    );
    let mut frames = BufReader::new(decode.0.stdout.take().unwrap());
    let mut sink = encode.0.stdin.take().unwrap();
    let mut frame = vec![0; w as usize * h as usize * 4];
    let mut out = frame.clone();
    log.stage = "stream";
    while frames.read(&mut frame[..1])? == 1 {
        frames
            .read_exact(&mut frame[1..])
            .map_err(|e| err(format!("Incomplete raw frame: {e}")))?;
        let t = log.decoded as f64 / fps as f64;
        log.decoded += 1;
        let start = Instant::now();
        layout.compose(
            &frame,
            camera.at(t),
            draw_cursor.then(|| cursor.position_at(t)),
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
    // The Matroska demuxer can report premature EOF yet return success. Our
    // silent capture has one video stream; the 30 fps conversion should span
    // its probed duration (one frame of tolerance for timestamp rounding).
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
