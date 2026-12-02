//! A live recording: the worker thread that owns FFmpeg, the state the UI polls, the
//! one-time fallback to GDI and libx264, and publishing the finished take.
use crate::{
    atomic, capabilities, capture_command, capture_progress, err, export, monitors,
    settings::Settings,
    take::{Take, fresh_dir},
};
#[cfg(windows)]
use crate::{windows_pointer, windows_timing};
use floe_core::{CursorSample, CursorTrack, Scene};
use std::{
    fs,
    io::{self, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant},
};

/// Output frames per media second, not the rate of unique desktop updates.
#[derive(Clone, Debug)]
pub struct CaptureRate {
    pub fps: Option<f64>,
    pub target: u32,
}
impl CaptureRate {
    fn new(frames: Option<u64>, media: f64, target: u32) -> Self {
        let fps = frames
            .filter(|_| media.is_finite() && media > 0.0)
            .map(|n| n as f64 / media);
        Self { fps, target }
    }

    pub fn below_target(&self) -> bool {
        self.fps
            .is_some_and(|fps| fps < f64::from(self.target) * 0.95)
    }
}

#[derive(Clone, Debug)]
pub enum State {
    Starting,
    Recording(Instant),
    Finalizing,
    Saved(PathBuf, CaptureRate),
    Error(String),
}
impl State {
    // Stop may win the lock before the first encoder progress report arrives.
    fn on_first_frame(&mut self, origin: Instant) {
        if matches!(self, Self::Starting) {
            *self = Self::Recording(origin);
        }
    }

    pub fn busy(&self) -> bool {
        matches!(self, Self::Starting | Self::Recording(_) | Self::Finalizing)
    }
}

pub fn supported() -> bool {
    cfg!(windows)
        || cfg!(target_os = "macos")
        || (cfg!(target_os = "linux")
            && std::env::var_os("DISPLAY").is_some()
            && std::env::var_os("WAYLAND_DISPLAY").is_none()
            && std::env::var("XDG_SESSION_TYPE").as_deref() != Ok("wayland"))
}
/// Give the Matroska muxer a chance to write its trailer on unexpected exits
/// from our loop. Never unlink or reopen the original, even if FFmpeg hangs.
struct CaptureChild(Child);
impl Drop for CaptureChild {
    fn drop(&mut self) {
        if matches!(self.0.try_wait(), Ok(Some(_))) {
            return;
        }
        if let Some(mut stdin) = self.0.stdin.take() {
            let _ = stdin.write_all(b"q\n");
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        while Instant::now() < deadline {
            match self.0.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) => thread::sleep(Duration::from_millis(20)),
                Err(_) => break,
            }
        }
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

fn log_tail(path: &Path) -> String {
    use std::io::{Read, Seek, SeekFrom};
    (|| -> io::Result<String> {
        let mut f = fs::File::open(path)?;
        let len = f.metadata()?.len();
        f.seek(SeekFrom::Start(len.saturating_sub(4096)))?;
        let mut b = Vec::new();
        f.read_to_end(&mut b)?;
        Ok(String::from_utf8_lossy(&b)
            .lines()
            .rfind(|l| {
                !l.trim().is_empty() && !l.starts_with("floe ") && !l.contains("Conversion failed!")
            })
            .unwrap_or("")
            .chars()
            .take(220)
            .collect())
    })()
    .unwrap_or_default()
}

enum CaptureEvent {
    Stop(Instant),
    First(u8, capture_progress::FirstReport),
}

/// UI polls a cheap snapshot; the worker owns both the encoder and the stop deadline.
pub struct Recording {
    state: Arc<Mutex<State>>,
    fallback: Arc<Mutex<Option<String>>>,
    stop: mpsc::Sender<CaptureEvent>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Recording {
    pub fn start(scene: Scene, settings: &Settings) -> io::Result<Self> {
        if !supported() {
            return Err(err(
                "Capture is unavailable in this session. Use native Windows, macOS or X11. Saved takes can still be reviewed here.",
            ));
        }
        let root = settings.library()?;
        let native =
            std::env::var_os("FLOE_CAPTURE_NATIVE").as_deref() == Some(std::ffi::OsStr::new("1"));
        let mut options = capture_command::Options::from_settings(settings, native);
        if cfg!(windows) {
            let monitor = monitors()
                .into_iter()
                .find(|m| settings.monitor.as_ref().is_none_or(|n| &m.name == n))
                .ok_or_else(|| {
                    err("Selected monitor not connected. Choose an available monitor in Settings.")
                })?;
            options.use_ddagrab = !settings.force_gdi && monitor.duplication.is_some();
            options.monitor = Some(monitor);
        }
        let microphone = settings.microphone;
        let (stop, rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(State::Starting));
        let shared = state.clone();
        let fallback = Arc::new(Mutex::new(None));
        let warning = fallback.clone();
        let reports = stop.clone();
        let worker = thread::Builder::new()
            .name("floe-capture".into())
            .spawn(move || {
                let result = record(
                    &root,
                    scene,
                    options,
                    microphone,
                    rx,
                    reports,
                    |origin| shared.lock().unwrap().on_first_frame(origin),
                    |reason| {
                        *warning.lock().unwrap() = Some(reason);
                        let mut state = shared.lock().unwrap();
                        if !matches!(*state, State::Finalizing) {
                            *state = State::Starting;
                        }
                    },
                );
                *shared.lock().unwrap() = match result {
                    Ok((dir, rate)) => State::Saved(dir, rate),
                    Err(e) => State::Error(e.to_string()),
                };
            })?;
        Ok(Self {
            state,
            stop,
            worker: Some(worker),
            fallback,
        })
    }
    pub fn fallback_reason(&self) -> Option<String> {
        self.fallback.lock().unwrap().clone()
    }
    pub fn status(&self) -> State {
        self.state.lock().unwrap().clone()
    }
    pub fn stop(&self) {
        let mut s = self.state.lock().unwrap();
        if matches!(*s, State::Starting | State::Recording(_)) {
            *s = State::Finalizing;
            let _ = self.stop.send(CaptureEvent::Stop(Instant::now()));
        }
    }
}
impl Drop for Recording {
    fn drop(&mut self) {
        self.stop();
        if let Some(w) = self.worker.take() {
            let _ = w.join();
        }
    }
}
fn record(
    root: &Path,
    scene: Scene,
    mut options: capture_command::Options,
    microphone: bool,
    events: mpsc::Receiver<CaptureEvent>,
    reports: mpsc::Sender<CaptureEvent>,
    on_first_frame: impl Fn(Instant),
    on_fallback: impl Fn(String),
) -> io::Result<(PathBuf, CaptureRate)> {
    let input = capture_command::Input::current()?;
    // Look for the microphone before reserving a take, so a missing device leaves no folder.
    if microphone {
        options.microphone = Some(capture_command::Microphone::find(&input)?);
    }
    let dir = fresh_dir(root)?;
    let log = dir.join("capture.log");
    if matches!(input, capture_command::Input::Gdi) {
        let info = capabilities::discover(options.cpu_only);
        options.encoder = info.encoder;
        options.use_ddagrab &= info.ddagrab;
        let mut f = fs::File::create(&log)?;
        writeln!(
            f,
            "floe ffmpeg: {} ddagrab={} video_encoders={}",
            info.version,
            info.ddagrab,
            info.encoders.join(",")
        )?;
    }
    let session = Session {
        dir: &dir,
        log: &log,
        scene: &scene,
        input: &input,
        events: &events,
        reports: &reports,
        on_first_frame: &on_first_frame,
    };
    for attempt in 0..=1 {
        if events
            .try_iter()
            .any(|e| matches!(e, CaptureEvent::Stop(_)))
        {
            return Err(err(format!(
                "Recording cancelled before starting FFmpeg. Files: {}",
                dir.display()
            )));
        }
        match record_attempt(
            &session,
            &options,
            attempt,
            capture_command::command(&input, &options),
        )? {
            Attempt::Saved(rate) => return Ok((dir, rate)),
            Attempt::Fallback(reason) => {
                on_fallback(reason.clone());
                if let Ok(mut f) = fs::OpenOptions::new().append(true).open(&log) {
                    let _ = writeln!(f, "floe fallback: {reason}");
                }
                let failed = dir.join("source.mkv");
                retain_first_attempt(&failed)?;
                options.use_ddagrab = false;
                options.encoder = capabilities::Encoder::Cpu;
            }
        }
    }
    Err(err("Capture fallback exhausted"))
}

fn retain_first_attempt(source: &Path) -> io::Result<()> {
    if source.try_exists()? {
        fs::rename(source, source.with_file_name("source-attempt-1.mkv"))?;
    }
    Ok(())
}

enum Attempt {
    Saved(CaptureRate),
    Fallback(String),
}
/// What the capture attempts of one recording share.
struct Session<'a, F> {
    /// The take folder.
    dir: &'a Path,
    /// `capture.log` in the take folder.
    log: &'a Path,
    scene: &'a Scene,
    input: &'a capture_command::Input,
    /// Stop requests from the UI and progress from the FFmpeg log reader.
    events: &'a mpsc::Receiver<CaptureEvent>,
    /// Sends into `events`.
    reports: &'a mpsc::Sender<CaptureEvent>,
    on_first_frame: &'a F,
}
/// Run FFmpeg once with `c` and save the take, or ask for the fallback.
fn record_attempt(
    session: &Session<'_, impl Fn(Instant)>,
    options: &capture_command::Options,
    attempt: u8,
    mut c: Command,
) -> io::Result<Attempt> {
    let Session {
        dir,
        log,
        scene,
        input,
        events,
        on_first_frame,
        ..
    } = *session;
    let reports = session.reports.clone();
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        /// Process creation flag that runs the capture above normal priority.
        const ABOVE_NORMAL_PRIORITY_CLASS: u32 = 0x0000_8000;
        // creation_flags replaces the previous value: retain CREATE_NO_WINDOW.
        c.creation_flags(crate::tools::CREATE_NO_WINDOW | ABOVE_NORMAL_PRIORITY_CLASS);
    }

    let mut stderr = fs::OpenOptions::new().create(true).append(true).open(log)?;
    let encoder = options.encoder.name();
    let method = if options.use_ddagrab {
        "ddagrab"
    } else {
        match input {
            capture_command::Input::Gdi => "gdigrab",
            capture_command::Input::X11(_) => "x11grab",
            capture_command::Input::AvFoundation => "avfoundation",
        }
    };
    let args: Vec<_> = c
        .get_args()
        .map(|a| a.to_string_lossy())
        .map(|a| {
            if a.starts_with("audio=") {
                "audio=<microphone>".into()
            } else {
                a
            }
        })
        .collect();
    writeln!(
        stderr,
        "floe start: attempt={} capture={method} encoder={encoder} logical_cpus={} args={args:?} output=source.mkv",
        attempt + 1,
        std::thread::available_parallelism().map_or(1, usize::from)
    )?;
    let start = Instant::now();
    let mut child = CaptureChild(
        c.arg(dir.join("source.mkv"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(stderr)
            .spawn()
            .map_err(|e| {
                err(format!(
                    "Could not start FFmpeg ({e}). Reinstall Floe, which includes FFmpeg."
                ))
            })?,
    );
    #[cfg(windows)]
    let period = windows_timing::Period::begin();
    let pipe = child.0.stdout.take().unwrap();
    let progress = thread::Builder::new()
        .name("floe-capture-progress".into())
        .spawn(move || {
            capture_progress::read(BufReader::new(pipe), |report| {
                let _ = reports.send(CaptureEvent::First(attempt, report));
            })
        })?;
    let mut pointer = CursorTrack::new();
    #[cfg(windows)]
    let mut sampler = windows_pointer::PointerSampler::new(
        options.monitor.as_ref().expect("resolved Windows monitor"),
    );
    #[cfg(windows)]
    let mut cursor_polls = 0_u64;
    let mut origin = None;
    let mut stopping = None;
    loop {
        #[cfg(windows)]
        if stopping.is_none() {
            cursor_polls += 1;
        }
        #[cfg(windows)]
        if stopping.is_none()
            && let Some((x, y, click)) = sampler.sample()
        {
            let t = start.elapsed().as_secs_f64();
            let p = floe_core::Vec2::new(x, y);
            pointer.push_sample(t, p);
            if click {
                pointer.push_click(t, p, floe_core::MouseButton::Left)
            }
        }
        if let Some(status) = child.0.try_wait()? {
            if !status.success()
                && stopping.is_none()
                && attempt == 0
                && (options.use_ddagrab || options.encoder != capabilities::Encoder::Cpu)
                && start.elapsed() <= Duration::from_secs(5)
            {
                let _ = progress.join();
                // A stop queued at the point of failure must not restart the take.
                if events
                    .try_iter()
                    .any(|e| matches!(e, CaptureEvent::Stop(_)))
                {
                    return Err(err(format!(
                        "Capture stopped; partial files in {}",
                        dir.display()
                    )));
                }
                return Ok(Attempt::Fallback(format!(
                    "{method}/{encoder} failed ({status}): {}. Using GDI / libx264.",
                    log_tail(log)
                )));
            }
            if !status.success() || stopping.is_none() {
                return Err(err(format!(
                    "Capture ended: {}. Files: {}",
                    log_tail(log),
                    dir.display()
                )));
            }
            break;
        }
        if stopping.is_some_and(|s: Instant| s.elapsed() > Duration::from_secs(10)) {
            return Err(err(format!(
                "Encoder did not stop in time; the partial source is in {}",
                dir.display()
            )));
        }
        if stopping.is_none() && origin.is_none() && start.elapsed() > Duration::from_secs(25) {
            return Err(err(format!("No frames arrived. Check {}", log.display())));
        }
        // Stop and first progress wake immediately. Only Windows needs to wake
        // frequently while recording (to sample the unembedded pointer).
        let poll_ms = if cfg!(windows) || stopping.is_some() {
            12
        } else {
            200
        };
        match events.recv_timeout(Duration::from_millis(poll_ms)) {
            Ok(CaptureEvent::First(id, report)) if id == attempt => {
                let o = report.origin(start);
                origin = Some(o);
                if stopping.is_none() {
                    on_first_frame(o);
                }
            }
            Ok(CaptureEvent::Stop(request)) if stopping.is_none() => {
                stopping = Some(request);
                if let Some(mut stdin) = child.0.stdin.take() {
                    let _ = stdin.write_all(b"q\n");
                }
            }
            _ => (),
        }
    }
    let exited = Instant::now();
    #[cfg(windows)]
    {
        let active = period.0;
        drop(period);
        if let Ok(mut file) = fs::OpenOptions::new().append(true).open(log) {
            let sample_wall_s = stopping
                .unwrap_or(exited)
                .saturating_duration_since(start)
                .as_secs_f64();
            let _ = writeln!(
                file,
                "floe cursor: polls={cursor_polls} sampling_wall_s={sample_wall_s:.6} timer_1ms_requested={active}"
            );
        }
    }
    // The encoder has closed its progress pipe. Missing telemetry must not
    // invalidate a playable take (ffprobe below remains authoritative).
    let totals = progress
        .join()
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    let probe_start = Instant::now();
    let probe = export::probe(&dir.join("source.mkv"))?;
    let probe_ms = probe_start.elapsed().as_millis();
    let origin = origin
        .or_else(|| totals.first.map(|r| r.origin(start)))
        .unwrap_or(start);
    let offset = origin.duration_since(start).as_secs_f64();
    trim_pointer(&mut pointer, offset, probe.duration);
    let take = Take {
        version: 1,
        scene: scene.clone(),
        pointer,
        duration: probe.duration,
        fps: options.fps,
    };
    atomic::replace(
        &dir.join("take.json"),
        &dir.join("take.partial.json"),
        |out| Ok(serde_json::to_writer(out, &take)?),
    )?;
    // One best-effort line at completion, never synchronous logging per frame.
    // dup/drop are FFmpeg output sync counters, not missed device samples.
    if let Ok(mut f) = fs::OpenOptions::new().append(true).open(log) {
        let number = |v: Option<u64>| v.map_or_else(|| "na".into(), |n| n.to_string());
        let first_ms = totals
            .first
            .map(|r| r.at.duration_since(start).as_millis() as u64);
        let start_pts = probe
            .video_start
            .map_or_else(|| "na".into(), |s| format!("{s:.6}"));
        let speed = totals.speed.as_deref().unwrap_or("na");
        let first_mux = totals
            .first
            .map(|r| r.media.as_micros().to_string())
            .unwrap_or_else(|| "na".into());
        let _ = writeln!(
            f,
            "floe capture: speed={speed} first_mux_us={first_mux} video_start_pts_s={start_pts} capture={method} encoder={encoder} cursor_origin_estimate_s={offset:.6} resolution={} fps={} microphone={} first_progress_ms={} stop_to_exit_ms={} probe_ms={probe_ms} wall_ms={} media_s={:.3} frames={} dup_frames={} drop_frames={} cursor_samples={}",
            options.resolution.label(),
            options.fps,
            options.microphone.is_some(),
            number(first_ms),
            number(stopping.map(|t| exited.saturating_duration_since(t).as_millis() as u64)),
            start.elapsed().as_millis(),
            probe.duration,
            number(totals.frames),
            number(totals.dup),
            number(totals.drop),
            take.pointer.samples.len()
        );
    }
    Ok(Attempt::Saved(CaptureRate::new(
        totals.frames,
        probe.duration,
        options.fps,
    )))
}

/// Crop the wall-clock samples to the actual media interval. Merely clamping
/// timestamps piles up preroll samples at t=0 and starts the spring at the
/// wrong position. Preserve the interpolated position at each cut instead.
fn trim_pointer(pointer: &mut CursorTrack, offset: f64, duration: f64) {
    let end = offset + duration;
    if !pointer.is_empty() {
        let first = pointer.position_at(offset);
        let last = pointer.position_at(end);
        pointer.samples.retain_mut(|s| {
            let interior = offset < s.t && s.t < end;
            s.t -= offset;
            interior
        });
        pointer
            .samples
            .insert(0, CursorSample { t: 0., pos: first });
        pointer.push_sample(duration, last);
    }
    pointer.clicks.retain_mut(|e| {
        let in_media = (offset..end).contains(&e.t);
        e.t -= offset;
        in_media
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use floe_core::{MouseButton, Vec2};

    #[cfg(unix)]
    #[test]
    fn early_failure_preserves_source_retries_only_once_and_honors_stop() {
        let root = crate::scratch::Scratch::new("attempt");
        let log = root.join("capture.log");
        let mut o = capture_command::Options::from_settings(&Settings::default(), false);
        o.use_ddagrab = true;
        let input = capture_command::Input::Gdi;
        let scene = Scene::default();
        let run = |attempt: u8, stop: bool| {
            let (tx, rx) = mpsc::channel();
            if stop {
                tx.send(CaptureEvent::Stop(Instant::now())).unwrap();
            }
            let mut cmd = Command::new("sh");
            cmd.args([
                "-c",
                r#"printf partial > "$1"; echo 'device unavailable' >&2; exit 3"#,
                "floe-test",
            ]);
            let session = Session {
                dir: &root,
                log: &log,
                scene: &scene,
                input: &input,
                events: &rx,
                reports: &tx,
                on_first_frame: &|_| {},
            };
            record_attempt(&session, &o, attempt, cmd)
        };
        assert!(
            matches!(run(0,false),Ok(Attempt::Fallback(s)) if s.contains("device unavailable"))
        );
        let src = root.join("source.mkv");
        retain_first_attempt(&src).unwrap();
        assert!(!src.exists());
        assert!(run(1, false).is_err());
        assert!(src.exists());
        assert_eq!(
            fs::read(root.join("source-attempt-1.mkv")).unwrap(),
            b"partial"
        );
        assert!(run(0, true).is_err());
    }
    #[test]
    fn output_fps_uses_media_duration_and_strict_threshold() {
        let rate = super::CaptureRate::new(Some(360), 13.033, 60);
        assert!((rate.fps.unwrap() - 27.622).abs() < 0.001);
        assert!(rate.below_target());
        assert!(!super::CaptureRate::new(Some(570), 10.0, 60).below_target());
        assert!(super::CaptureRate::new(Some(569), 10.0, 60).below_target());
        assert_eq!(super::CaptureRate::new(None, 1.0, 60).fps, None);
        assert_eq!(super::CaptureRate::new(Some(0), 0.0, 60).fps, None);
    }

    #[test]
    fn late_first_frame_never_reopens_a_stopping_recording() {
        let now = Instant::now();
        let mut state = State::Starting;
        state.on_first_frame(now);
        assert!(matches!(state, State::Recording(t) if t == now));
        let mut state = State::Finalizing;
        state.on_first_frame(now);
        assert!(matches!(state, State::Finalizing));
    }

    #[test]
    fn media_clock_crops_and_interpolates_instead_of_clamping_timestamps() {
        let mut track = CursorTrack::new();
        for (t, x) in [(0., 0.), (2., 0.5), (4., 1.)] {
            track.push_sample(t, Vec2::new(x, 0.));
        }
        for t in [0., 1., 2., 3., 4.] {
            track.push_click(t, Vec2::CENTER, MouseButton::Left);
        }
        trim_pointer(&mut track, 1., 2.);
        assert_eq!(track.position_at(0.).x, 0.25);
        assert_eq!(track.position_at(1.).x, 0.5);
        assert_eq!(track.position_at(2.).x, 0.75);
        assert!(track.samples.windows(2).all(|s| s[0].t < s[1].t));
        assert_eq!(
            track.clicks.iter().map(|e| e.t).collect::<Vec<_>>(),
            [0., 1.]
        );

        // Backends with a baked-in pointer must stay empty.
        let mut baked = CursorTrack::new();
        trim_pointer(&mut baked, 0., 1.);
        assert!(baked.is_empty());
    }
}
