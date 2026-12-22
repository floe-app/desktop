use super::*;
use crate::{
    settings::{Quality, Settings},
    take::{ReadError, fresh_dir},
};
use std::{
    ops::ControlFlow,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// Frames processed across all passes, including the palette pass for GIFs.
/// `expected` comes from the probed duration, so the count can be slightly off.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExportProgress {
    pub frames: u64,
    pub expected: u64,
}
impl ExportProgress {
    /// Share done, from 0 to 1.
    pub fn fraction(self) -> f32 {
        if self.expected == 0 {
            0.
        } else {
            (self.frames as f32 / self.expected as f32).min(1.)
        }
    }
    /// Whole percent done, rounded down so 100 means finished.
    pub fn percent(self) -> u32 {
        (self.fraction() * 100.).floor() as u32
    }
    /// Time left at the pace so far, once that pace means something: after 2% of the
    /// frames and half a second.
    pub fn remaining(self, elapsed: Duration) -> Option<Duration> {
        let done = f64::from(self.fraction());
        if done < 0.02 || elapsed < Duration::from_millis(500) {
            return None;
        }
        Some(elapsed.mul_f64((1. - done) / done))
    }
}

struct JobLog {
    decode: fs::File,
    render: fs::File,
    decoded: u64,
    submitted: u64,
    stage: &'static str,
    compose_time: Duration,
    /// Colour conversion to and from the 4:2:0 frames on the pipes.
    convert_time: Duration,
    /// Where the pipeline waited, to tell which stage holds an export back.
    stream: StreamTimes,
}
impl JobLog {
    fn open(job: &Path, format: ExportFormat) -> io::Result<Self> {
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
        let (codec, pix_fmt) = match format {
            ExportFormat::Mp4 => ("libx264", "yuv420p"),
            ExportFormat::Gif => ("gif", "rgba"),
        };
        writeln!(
            render,
            "floe render: output={} codec={codec} format={pix_fmt}",
            format.file_name()
        )?;
        Ok(Self {
            decode,
            render,
            decoded: 0,
            submitted: 0,
            stage: "metadata",
            compose_time: Duration::ZERO,
            convert_time: Duration::ZERO,
            stream: StreamTimes::default(),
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
            "floe render: {outcome} frames_submitted={} compose_ms={} convert_ms={} {} export_elapsed_ms={elapsed}",
            self.submitted,
            self.compose_time.as_millis(),
            self.convert_time.as_millis(),
            self.stream
        );
        dec.and(enc)
    }
}

/// Render a new MP4 with the export options in `settings`. A new exclusive directory
/// and rename mean a failed or concurrent render never truncates an existing export.
/// The raw source is never changed.
pub fn export(
    dir: &Path,
    override_scene: Option<Scene>,
    settings: &Settings,
) -> io::Result<PathBuf> {
    export_with(dir, override_scene, settings, |_| ControlFlow::Continue(()))
}

/// `export`, reporting progress after every frame as [`export_as`] does.
pub fn export_with(
    dir: &Path,
    override_scene: Option<Scene>,
    settings: &Settings,
    on_progress: impl FnMut(ExportProgress) -> ControlFlow<()>,
) -> io::Result<PathBuf> {
    export_as(dir, override_scene, &settings.export, on_progress)
}

/// Render a new file of the take in `dir` as `options` describe, kept within the
/// take's size and frame rate (see [`ExportOptions::plan`]). Each export goes to a new
/// exclusive folder and is renamed into place, so a failed or concurrent render never
/// truncates an existing export. The raw source is never changed.
///
/// Progress is reported after every frame. `on_progress` runs on the thread that
/// called this; returning `Break` cancels the export, which then fails with
/// `ErrorKind::Interrupted` and leaves nothing behind.
///
/// MP4 exports always encode with libx264. Screen recordings are mostly still, which
/// x264 compresses far better than the GPU encoders at the same quality, and it is
/// fast enough not to hold an export back once frames reach it as 4:2:0.
pub fn export_as(
    dir: &Path,
    override_scene: Option<Scene>,
    options: &ExportOptions,
    on_progress: impl FnMut(ExportProgress) -> ControlFlow<()>,
) -> io::Result<PathBuf> {
    export_as_with_publish(dir, override_scene, options, on_progress, || {
        ControlFlow::Continue(())
    })
}

/// libx264 options for an export at `quality`. Frames arrive as limited-range
/// BT.709 4:2:0 and are tagged that way, so players show the colours as composed.
pub(super) fn x264_args(quality: Quality) -> Vec<String> {
    let (crf, preset) = quality.export_crf();
    let crf = crf.to_string();
    // `-threads 0` lets x264 use every core; four threads held 1080p60 to ~44 fps.
    [
        "-c:v", "libx264", "-threads", "0", "-preset", preset, "-crf", &crf,
    ]
    .into_iter()
    .chain(["-pix_fmt", "yuv420p"])
    .chain(COLOUR_TAGS)
    .map(str::to_owned)
    .collect()
}

const PALETTE_FILE: &str = "palette.bgra";

/// Only the palette survives between GIF passes. Remove it even if a pass fails.
struct GifPalette(PathBuf);
impl Drop for GifPalette {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

/// The first pass counts changed colours; the second dithers with that global palette.
fn gif_filters(quality: Quality) -> (&'static str, &'static str) {
    match quality {
        Quality::Standard => (
            "palettegen=max_colors=128:stats_mode=diff",
            "[0:v][1:v]paletteuse=dither=bayer:bayer_scale=3:diff_mode=rectangle",
        ),
        Quality::High => (
            "palettegen=max_colors=256:stats_mode=diff",
            "[0:v][1:v]paletteuse=dither=bayer:bayer_scale=2:diff_mode=rectangle",
        ),
        Quality::Maximum => (
            "palettegen=max_colors=256:stats_mode=diff",
            "[0:v][1:v]paletteuse=dither=floyd_steinberg:diff_mode=rectangle",
        ),
    }
}

/// FFmpeg filtergraph that keeps and concatenates multiple source segments before
/// resampling to constant `rate` and `dw`×`dh`. Resets stream PTS to 0 before
/// trimming so recordings with a non-zero container `start_time` align cleanly.
pub(super) fn video_cut_filter(segments: &[(f64, f64)], rate: u32, dw: u32, dh: u32) -> String {
    let n = segments.len();
    let splits: String = (0..n).map(|i| format!("[v{i}]")).collect();
    let mut parts = Vec::with_capacity(n + 2);
    parts.push(format!("[0:v:0]setpts=PTS-STARTPTS,split={n}{splits}"));
    for (i, &(start, end)) in segments.iter().enumerate() {
        parts.push(format!(
            "[v{i}]trim=start={start:.6}:end={end:.6},setpts=PTS-STARTPTS[vc{i}]"
        ));
    }
    let inputs: String = (0..n).map(|i| format!("[vc{i}]")).collect();
    parts.push(format!(
        "{inputs}concat=n={n}:v=1:a=0,fps={rate},scale={dw}:{dh}:flags=area[vout]"
    ));
    parts.join(";")
}

/// FFmpeg filtergraph that keeps and concatenates the matching audio segments from
/// input stream `1:a:0` so microphone audio stays locked to video across every cut.
///
/// The segments are times on the video's clock, whose first frame plays `lead` seconds
/// into the file. The microphone may start or stop at another moment, so its track is
/// put on that clock first and silence fills what it does not cover: every segment is
/// then as long as its video, and none moves the ones after it.
pub(super) fn audio_cut_filter(segments: &[(f64, f64)], lead: f64) -> String {
    let n = segments.len();
    let splits: String = (0..n).map(|i| format!("[a{i}]")).collect();
    let mut parts = Vec::with_capacity(n + 2);
    parts.push(format!(
        "[1:a:0]asetpts=PTS-{lead:.6}/TB,aresample=async=1:first_pts=0,apad,asplit={n}{splits}"
    ));
    for (i, &(start, end)) in segments.iter().enumerate() {
        parts.push(format!(
            "[a{i}]atrim=start={start:.6}:end={end:.6},asetpts=PTS-STARTPTS[ac{i}]"
        ));
    }
    let inputs: String = (0..n).map(|i| format!("[ac{i}]")).collect();
    parts.push(format!("{inputs}concat=n={n}:v=0:a=1[aout]"));
    parts.join(";")
}

/// How the 4:2:0 frames sent to the encoder are coded.
const COLOUR_TAGS: [&str; 8] = [
    "-color_range",
    "tv",
    "-colorspace",
    "bt709",
    "-color_primaries",
    "bt709",
    "-color_trc",
    "bt709",
];

/// Like [`export_as`], with one last chance to cancel while FFmpeg finishes.
/// After validation, `before_publish` runs just before the rename. Returning
/// `Break` here also leaves no export and returns `ErrorKind::Interrupted`.
pub fn export_as_with_publish(
    dir: &Path,
    override_scene: Option<Scene>,
    options: &ExportOptions,
    mut on_progress: impl FnMut(ExportProgress) -> ControlFlow<()>,
    before_publish: impl FnOnce() -> ControlFlow<()>,
) -> io::Result<PathBuf> {
    // Do not let fresh_dir create an absent take just to log the error.
    if !fs::metadata(dir)?.is_dir() {
        return Err(err("Take must be a directory"));
    }
    let start = Instant::now();
    let job = fresh_dir(&dir.join("renders"))?;
    let mut log = JobLog::open(&job, options.format)?;
    let result = render(
        dir,
        &job,
        override_scene,
        options,
        &mut log,
        &mut on_progress,
        before_publish,
    );
    if let Err(e) = &result
        && e.kind() == io::ErrorKind::Interrupted
    {
        // A cancelled export is not a failure to inspect; it leaves no trace.
        drop(log);
        let _ = fs::remove_dir_all(&job);
        return result;
    }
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
    options: &ExportOptions,
    log: &mut JobLog,
    on_progress: &mut dyn FnMut(ExportProgress) -> ControlFlow<()>,
    before_publish: impl FnOnce() -> ControlFlow<()>,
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
    let take_rate = take.frame_rate();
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
    let plan = options.plan((src.w, src.h), take_rate);
    let (w, h) = (plan.width, plan.height);
    let dims = format!("{w}x{h}");
    // Frames are taken from the source at the export's rate, which may be below the
    // take's; the camera and pointer are planned at the take's rate either way, so
    // they move as they do in the studio.
    let rate = plan.fps;
    let fps = f64::from(rate);
    let has_audio = src.audio && plan.format.supports_audio();
    // Kept segments come from the outer trim minus any interior cut fragments; the
    // camera and pointer are still planned over the untouched source so zooms and
    // cursor motion match the studio across every cut.
    let segments = scene.kept_segments(src.duration);
    let kept_total = floe_core::segments_duration(&segments);
    // A microphone heard before the first frame needs the cut too, or it would play late.
    let single_cut = if segments.len() == 1
        && (scene.trim.is_some() || !scene.cuts.is_empty() || src.lead > 0.)
    {
        let (from, to) = segments[0];
        Some([
            "-ss".to_string(),
            src.seek(from),
            "-t".to_string(),
            format!("{:.6}", to - from),
        ])
    } else {
        None
    };
    let multi_segment = segments.len() > 1;
    let expected = (kept_total * fps).round() as u64;
    let kept_desc: Vec<String> = segments
        .iter()
        .map(|(s, e)| format!("{s:.6}..{e:.6}"))
        .collect();
    writeln!(
        log.decode,
        "floe decode: input_size={}x{} duration_s={:.6} kept_s={} output_size={dims} expected_frames_approx={expected}",
        src.w,
        src.h,
        src.duration,
        kept_desc.join(",")
    )?;
    let motion = Motion::new(
        &take.pointer,
        &scene,
        src.duration,
        src.duration,
        take_rate as f32,
    );
    let (dw, dh) = decode_size(src.w, src.h, w, h, &scene);
    writeln!(log.decode, "floe decode: decode_size={dw}x{dh}")?;
    let layout =
        FrameLayout::new(w as usize, h as usize, &scene).with_source(dw as usize, dh as usize);
    let partial_name = plan.format.partial_file_name();
    let partial = job.join(partial_name);
    let mut decoder = program("ffmpeg");
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// Process creation flag that runs the decoder above normal priority.
        const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
        // The decoder converts every frame to RGBA on one thread. On its own it runs
        // at ~200 fps, but while compose and x264 keep every core busy that thread
        // waits its turn and the whole export slows to its pace. It needs ~3 ms a
        // frame, so running it first costs compose little. creation_flags replaces
        // the previous value: retain CREATE_NO_WINDOW.
        decoder.creation_flags(crate::tools::CREATE_NO_WINDOW | ABOVE_NORMAL_PRIORITY_CLASS);
    }
    decoder.args(["-v", "error", "-xerror", "-nostdin"]);
    if let Some(cut) = &single_cut {
        decoder.args(cut);
    }
    decoder.arg("-i").current_dir(dir).arg("source.mkv");
    if multi_segment {
        decoder.args([
            "-filter_complex",
            &video_cut_filter(&segments, rate, dw, dh),
            "-map",
            "[vout]",
            "-an",
        ]);
    } else {
        decoder.args([
            "-map",
            "0:v:0",
            "-an",
            "-vf",
            &format!("setpts=PTS-STARTPTS,fps={rate},scale={dw}:{dh}:flags=area"),
        ]);
    }
    decoder
        .args([
            "-pix_fmt", "rgba", "-threads", "2", "-f", "rawvideo", "pipe:1",
        ])
        .stdout(Stdio::piped())
        .stderr(log.decode.try_clone()?);

    let mut encoder = program("ffmpeg");
    let mut passes = Vec::new();
    let encoder_args = match plan.format {
        ExportFormat::Mp4 => {
            encoder
                .args(["-v", "error", "-n", "-f", "rawvideo", "-pix_fmt", "yuv420p"])
                .args(COLOUR_TAGS)
                .args(["-video_size", &dims, "-framerate", &rate.to_string()])
                .args(["-i", "pipe:0"]);
            if has_audio {
                // The microphone track is re-encoded from the untouched source next to the take.
                if multi_segment {
                    encoder
                        .args(["-i", "../../source.mkv"])
                        .args(["-filter_complex", &audio_cut_filter(&segments, src.lead)])
                        .args(["-map", "0:v:0", "-map", "[aout]"])
                        .args(["-c:a", "aac", "-b:a", "160k"]);
                } else {
                    encoder
                        .args(single_cut.iter().flatten())
                        .args(["-i", "../../source.mkv", "-map", "0:v:0", "-map", "1:a:0"])
                        .args(["-c:a", "aac", "-b:a", "160k"]);
                }
            } else {
                encoder.arg("-an");
            }
            let encoder_args = x264_args(plan.quality);
            encoder
                .args(&encoder_args)
                .args(["-movflags", "+faststart"]);
            encoder_args
        }
        ExportFormat::Gif => {
            // With split, paletteuse queues the whole video until palettegen reaches EOF.
            // Replay the same decoder and composition instead, keeping one 16x16 BGRA frame.
            let (generate, apply) = gif_filters(plan.quality);
            encoder
                .args(["-v", "error", "-n", "-f", "rawvideo", "-pix_fmt", "rgba"])
                .args(["-video_size", &dims, "-framerate", &rate.to_string()])
                .args(["-i", "pipe:0"]);
            let mut palette = program("ffmpeg");
            palette
                .args(encoder.get_args())
                .args(["-vf", generate, "-pix_fmt", "bgra", "-threads", "1"])
                .args(["-f", "rawvideo", PALETTE_FILE]);
            passes.push(palette);
            encoder
                .args(["-f", "rawvideo", "-pix_fmt", "bgra", "-video_size", "16x16"])
                .args(["-i", PALETTE_FILE, "-an"]);
            let encoder_args: Vec<String> = ["-filter_complex", apply, "-loop", "0", "-f", "gif"]
                .into_iter()
                .map(str::to_owned)
                .collect();
            encoder.args(&encoder_args);
            writeln!(log.render, "floe render: palette={generate}")?;
            encoder_args
        }
    };
    encoder.arg(partial_name);
    passes.push(encoder);
    writeln!(
        log.render,
        "floe render: size={dims} fps={rate} take_fps={take_rate} audio={has_audio} expected_frames_approx={expected} args={}",
        encoder_args.join(" ")
    )?;
    let (dw, dh, w, h) = (dw as usize, dh as usize, w as usize, h as usize);
    let out_len = match plan.format {
        ExportFormat::Mp4 => yuv::frame_len(w, h),
        ExportFormat::Gif => w * h * 4,
    };
    // Composed in RGBA, then converted to 4:2:0 for MP4 or written directly for GIF.
    let mut composed = if plan.format == ExportFormat::Mp4 {
        vec![0; w * h * 4]
    } else {
        Vec::new()
    };
    let _palette = (plan.format == ExportFormat::Gif).then(|| GifPalette(job.join(PALETTE_FILE)));
    let total = expected.saturating_mul(passes.len() as u64);
    for mut encoder in passes {
        log.stage = "start_decoder";
        let mut decode = Process(decoder.spawn()?);
        log.stage = "start_encoder";
        let mut encode = Process(
            encoder
                .current_dir(job)
                .stdin(Stdio::piped())
                .stderr(log.render.try_clone()?)
                .spawn()?,
        );
        log.stage = "stream";
        let times = stream(
            decode.0.stdout.take().unwrap(),
            encode.0.stdin.take().unwrap(),
            (dw * dh * 4, out_len),
            |index, frame, out| {
                let t = floe_core::source_time_at_output(&segments, index as f64 / fps);
                let start = Instant::now();
                match plan.format {
                    ExportFormat::Mp4 => {
                        layout.compose_frame(frame, &motion, t, scene.cursor.size, &mut composed);
                        let composed_at = Instant::now();
                        yuv::from_rgba(&composed, w, h, out);
                        log.compose_time += composed_at - start;
                        log.convert_time += composed_at.elapsed();
                    }
                    ExportFormat::Gif => {
                        layout.compose_frame(frame, &motion, t, scene.cursor.size, out);
                        log.compose_time += start.elapsed();
                    }
                }
                log.decoded += 1;
                log.submitted += 1;
                on_progress(ExportProgress {
                    frames: log.submitted,
                    expected: total,
                })
            },
        )?;
        log.stream.wait_decode += times.wait_decode;
        log.stream.wait_encode += times.wait_encode;
        log.stream.read += times.read;
        log.stream.write += times.write;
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
        // of tolerance per kept segment for timestamp rounding), whether or not there is audio.
        let count = times.frames;
        let tolerance = segments.len().max(1) as u64;
        if count == 0 || count.abs_diff(expected) > tolerance {
            return Err(err(format!(
                "Incomplete export: decoded {count} frames, expected about {expected}"
            )));
        }
    }
    log.stage = "record";
    options::write_record(job, plan, &scene)?;
    log.stage = "publish";
    let result = job.join(plan.format.file_name());
    if before_publish().is_break() {
        return Err(cancelled_export());
    }
    fs::rename(partial, &result)?;
    Ok(result)
}

fn cancelled_export() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "Export cancelled")
}

/// Frames each pipeline stage can hold: one being worked on, one ready, one spare.
const IN_FLIGHT: usize = 3;

/// Where a stream spent its time, as seen from each stage. Compose waiting on the
/// decoder means decoding (or its pipe) holds the export back; waiting on the encoder
/// means encoding (or its pipe) does. `read` and `write` are the reader and writer
/// threads blocked on the pipes themselves.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct StreamTimes {
    pub frames: u64,
    pub wait_decode: Duration,
    pub wait_encode: Duration,
    pub read: Duration,
    pub write: Duration,
}
impl std::fmt::Display for StreamTimes {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "wait_decode_ms={} wait_encode_ms={} read_ms={} write_ms={}",
            self.wait_decode.as_millis(),
            self.wait_encode.as_millis(),
            self.read.as_millis(),
            self.write.as_millis()
        )
    }
}

/// Run every raw frame of `frame_len` bytes from `decoder` through `compose` into an
/// `out_len`-byte frame for `encoder`. Reading and writing run on their own threads,
/// so the decoder, compose (here, on every core) and the encoder work at the same
/// time; neither pipe waits for compose. Buffers go round through bounded channels,
/// so at most `IN_FLIGHT` frames of each size exist. When any side fails the others
/// stop, and the error of the side that failed is returned. `compose` returning
/// `Break` stops the stream with `ErrorKind::Interrupted`. On success, returns the
/// frame count and where each stage waited.
pub(super) fn stream(
    decoder: impl Read + Send,
    encoder: impl Write + Send,
    (frame_len, out_len): (usize, usize),
    mut compose: impl FnMut(u64, &[u8], &mut [u8]) -> ControlFlow<()>,
) -> io::Result<StreamTimes> {
    let (decoded_tx, decoded_rx) = mpsc::sync_channel::<Vec<u8>>(IN_FLIGHT);
    let (free_frame_tx, free_frame_rx) = mpsc::sync_channel::<Vec<u8>>(IN_FLIGHT);
    let (composed_tx, composed_rx) = mpsc::sync_channel::<Vec<u8>>(IN_FLIGHT);
    let (free_out_tx, free_out_rx) = mpsc::sync_channel::<Vec<u8>>(IN_FLIGHT);
    for _ in 0..IN_FLIGHT {
        // Both receivers are alive and the channels have room for these.
        let _ = free_frame_tx.send(vec![0; frame_len]);
        let _ = free_out_tx.send(vec![0; out_len]);
    }
    thread::scope(|scope| {
        let reader = scope.spawn(move || -> io::Result<Duration> {
            let mut decoder = decoder;
            let mut read = Duration::ZERO;
            for mut frame in free_frame_rx {
                let start = Instant::now();
                let more = next_frame(&mut decoder, &mut frame)?;
                read += start.elapsed();
                if !more || decoded_tx.send(frame).is_err() {
                    break;
                }
            }
            Ok(read)
        });
        let writer = scope.spawn(move || -> io::Result<Duration> {
            let mut encoder = encoder;
            let mut write = Duration::ZERO;
            for out in composed_rx {
                let start = Instant::now();
                encoder
                    .write_all(&out)
                    .map_err(|e| err(format!("Writing frame to encoder: {e}")))?;
                write += start.elapsed();
                let _ = free_out_tx.send(out);
            }
            // Dropping `encoder` here closes the pipe, which ends the encoder's input.
            encoder.flush()?;
            Ok(write)
        });
        let mut times = StreamTimes::default();
        let mut cancelled = false;
        loop {
            let start = Instant::now();
            let Ok(frame) = decoded_rx.recv() else {
                break;
            };
            let decoded = Instant::now();
            times.wait_decode += decoded - start;
            let Ok(mut out) = free_out_rx.recv() else {
                break;
            };
            times.wait_encode += decoded.elapsed();
            if compose(times.frames, &frame, &mut out).is_break() {
                cancelled = true;
                break;
            }
            times.frames += 1;
            let composed = Instant::now();
            if composed_tx.send(out).is_err() {
                break;
            }
            times.wait_encode += composed.elapsed();
            let _ = free_frame_tx.send(frame);
        }
        // Unblock whichever side is still waiting on this one.
        drop((composed_tx, free_frame_tx, decoded_rx));
        let panicked = |side| err(format!("Frame {side} stopped unexpectedly"));
        let read = reader.join().unwrap_or_else(|_| Err(panicked("reader")));
        let wrote = writer.join().unwrap_or_else(|_| Err(panicked("writer")));
        if cancelled {
            return Err(cancelled_export());
        }
        (times.read, times.write) = (read?, wrote?);
        Ok(times)
    })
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
    let zoom = scene.max_zoom_scale();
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
