//! A live recording: the worker thread that owns FFmpeg, the state the UI polls, the
//! one-time fallback to software capture, and publishing the finished take.
use crate::pointer;
#[cfg(windows)]
use crate::windows_timing;
use crate::{
    atomic, capabilities, capture_command, capture_progress, err, export, monitors,
    project::fresh_project, settings::Settings, take::Take,
};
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
    /// Stopped while still starting, before it showed as recording. Nothing is kept,
    /// and the take folder the recording reserved is gone again (see `discard`).
    Cancelled,
    Error(String),
}
impl State {
    /// Show the recording as started, and whether it now is. Stop may win the lock
    /// before the first encoder progress report arrives: the recording then never
    /// showed as started, and the stop cancels it.
    fn on_first_frame(&mut self, origin: Instant) -> bool {
        if matches!(self, Self::Starting) {
            *self = Self::Recording(origin);
        }
        matches!(self, Self::Recording(_))
    }

    pub fn busy(&self) -> bool {
        matches!(self, Self::Starting | Self::Recording(_) | Self::Finalizing)
    }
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
        if let Some(problem) = crate::session_problem() {
            return Err(err(problem.message()));
        }
        let root = settings.library()?;
        let native =
            std::env::var_os("FLOE_CAPTURE_NATIVE").as_deref() == Some(std::ffi::OsStr::new("1"));
        let options = capture_command::Options::from_settings(settings, native);
        let selected = settings.monitor.clone();
        let force_gdi = settings.force_gdi;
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
                    selected.as_deref(),
                    force_gdi,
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
                    Ok(Outcome::Saved(dir, rate)) => State::Saved(dir, rate),
                    Ok(Outcome::Cancelled) => State::Cancelled,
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
/// How a recording that did not fail ended.
enum Outcome {
    Saved(PathBuf, CaptureRate),
    Cancelled,
}

/// Whether the UI has asked to stop. Drains the queue, which holds nothing else until
/// FFmpeg runs.
fn stop_requested(events: &mpsc::Receiver<CaptureEvent>) -> bool {
    events
        .try_iter()
        .any(|e| matches!(e, CaptureEvent::Stop(_)))
}

/// Keep the native enumeration index: AVFoundation uses it to select the screen.
fn select_monitor(
    list: Vec<crate::Monitor>,
    selected: Option<&str>,
) -> io::Result<(usize, crate::Monitor)> {
    list.into_iter()
        .enumerate()
        .find(|(_, m)| selected.is_none_or(|n| m.name == n))
        .ok_or_else(|| {
            err("Selected monitor not connected. Choose an available monitor in Settings.")
        })
}

fn record(
    root: &Path,
    scene: Scene,
    mut options: capture_command::Options,
    microphone: bool,
    selected: Option<&str>,
    force_gdi: bool,
    events: mpsc::Receiver<CaptureEvent>,
    reports: mpsc::Sender<CaptureEvent>,
    on_first_frame: impl Fn(Instant) -> bool,
    on_fallback: impl Fn(String),
) -> io::Result<Outcome> {
    // Probe before enumerating displays so the index is fresh when FFmpeg starts.
    let info = capabilities::discover(options.cpu_only);
    if stop_requested(&events) {
        return Ok(Outcome::Cancelled);
    }
    let (index, monitor) = select_monitor(monitors(), selected)?;
    options.use_ddagrab = !force_gdi && info.ddagrab && monitor.duplication.is_some();
    options.encoder = info.encoder;
    options.monitor = Some(monitor);
    let input = capture_command::Input::current(index)?;
    // Look for the microphone and the encoders before reserving a take, so a missing
    // device, or a stop while FFmpeg is asked what it can do, leaves no folder.
    if microphone {
        options.microphone = Some(capture_command::Microphone::find(&input)?);
    }
    if stop_requested(&events) {
        return Ok(Outcome::Cancelled);
    }
    let dir = fresh_project(root)?;
    let log = dir.join("capture.log");
    writeln!(
        fs::File::create(&log)?,
        "floe ffmpeg: {} ddagrab={} video_encoders={}",
        info.version,
        info.ddagrab,
        info.encoders.join(",")
    )?;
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
        let attempt = if stop_requested(&events) {
            Attempt::Cancelled
        } else {
            let sampler = options.monitor.as_ref().and_then(pointer::Sampler::open);
            // Keep a native cursor without a duplicate if sampling is unavailable.
            options.embed_cursor = sampler.is_none();
            record_attempt(
                &session,
                &options,
                attempt,
                capture_command::command(&input, &options),
                sampler,
            )?
        };
        match attempt {
            Attempt::Saved(rate) => return Ok(Outcome::Saved(dir, rate)),
            Attempt::Cancelled => {
                discard(&dir);
                return Ok(Outcome::Cancelled);
            }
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

/// What a recording writes into its take folder while it starts. A folder holding
/// nothing else is the recording's own and can go when it is cancelled.
const STARTUP_FILES: [&str; 2] = ["capture.log", "source.mkv"];

/// Remove the take folder `dir` of a recording cancelled while it started.
///
/// Only a folder holding nothing but [`STARTUP_FILES`] is removed. Anything else, such
/// as `source-attempt-1.mkv` from a failed first attempt, keeps the whole folder with
/// its log, so a failure can still be looked into. Best effort: a folder left behind
/// has no `take.json`, so the studio never opens it.
fn discard(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let names: Option<Vec<_>> = entries.map(|e| e.ok().map(|e| e.file_name())).collect();
    let Some(names) = names else { return };
    if !names
        .iter()
        .all(|n| STARTUP_FILES.iter().any(|f| n.as_os_str() == *f))
    {
        return;
    }
    for name in names {
        let _ = fs::remove_file(dir.join(name));
    }
    // Not `remove_dir_all`: a file that appeared since the check keeps the folder.
    let _ = fs::remove_dir(dir);
}

fn retain_first_attempt(source: &Path) -> io::Result<()> {
    if source.try_exists()? {
        fs::rename(source, source.with_file_name("source-attempt-1.mkv"))?;
    }
    Ok(())
}

enum Attempt {
    Saved(CaptureRate),
    /// Stopped before the recording showed as started; nothing is kept.
    Cancelled,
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
    /// Shows the recording as started; `false` when a stop got there first.
    on_first_frame: &'a F,
}
/// Run FFmpeg once with `c` and save the take, or ask for the fallback.
fn record_attempt(
    session: &Session<'_, impl Fn(Instant) -> bool>,
    options: &capture_command::Options,
    attempt: u8,
    mut c: Command,
    mut sampler: Option<pointer::Sampler>,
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
            capture_command::Input::AvFoundation(_) => "avfoundation",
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
    let mut cursor_polls = 0_u64;
    let mut origin = None;
    // The recording showed as started before any stop: the stop then saves the take
    // rather than cancelling it.
    let mut shown = false;
    let mut stopping = None;
    loop {
        if stopping.is_none() && sampler.is_some() {
            cursor_polls += 1;
        }
        if stopping.is_none()
            && let Some((x, y, click)) = sampler.as_mut().and_then(pointer::Sampler::sample)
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
                    "{method}/{encoder} failed ({status}): {}. Using {} / libx264.",
                    log_tail(log),
                    if matches!(input, capture_command::Input::Gdi) {
                        "GDI"
                    } else {
                        method
                    }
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
        // Sample faster than a frame to distinguish short primary presses on X11.
        let poll_ms = if stopping.is_some() || cfg!(windows) {
            12
        } else if sampler.is_some() {
            8
        } else {
            200
        };
        match events.recv_timeout(Duration::from_millis(poll_ms)) {
            Ok(CaptureEvent::First(id, report)) if id == attempt => {
                let o = report.origin(start);
                origin = Some(o);
                if stopping.is_none() {
                    shown = on_first_frame(o);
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
    {
        #[cfg(windows)]
        let active = {
            let active = period.0;
            drop(period);
            active
        };
        #[cfg(not(windows))]
        let active = false;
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
    // Stopped while the studio still said "Press R to cancel": a cancel, not a take.
    // FFmpeg may have muxed a few frames while it wound down; they were never shown
    // as recording and go with the folder.
    if stopping.is_some() && !shown {
        return Ok(Attempt::Cancelled);
    }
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

    #[test]
    fn a_disconnected_display_never_selects_another_one() {
        let list = || {
            ["Primary", "Side"]
                .map(|name| crate::Monitor {
                    name: name.into(),
                    left: 0,
                    top: 0,
                    width: 1280,
                    height: 800,
                    duplication: None,
                })
                .to_vec()
        };
        assert_eq!(select_monitor(list(), None).unwrap().0, 0);
        assert_eq!(select_monitor(list(), Some("Side")).unwrap().0, 1);
        assert!(select_monitor(list(), Some("Missing")).is_err());
        assert!(select_monitor(vec![], None).is_err());
    }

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
                on_first_frame: &|_| true,
            };
            record_attempt(&session, &o, attempt, cmd, None)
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
    #[cfg(unix)]
    #[test]
    fn a_stop_before_the_first_frame_is_a_cancel() {
        let root = crate::scratch::Scratch::new("cancel");
        let log = root.join("capture.log");
        let o = capture_command::Options::from_settings(&Settings::default(), false);
        let input = capture_command::Input::Gdi;
        let scene = Scene::default();
        let (tx, rx) = mpsc::channel();
        tx.send(CaptureEvent::Stop(Instant::now())).unwrap();
        // Like FFmpeg asked to quit before its first frame: it reads the `q`, writes
        // an empty output and exits cleanly without reporting progress.
        let mut cmd = Command::new("sh");
        cmd.args(["-c", r#"read q; : > "$1""#, "floe-test"]);
        let session = Session {
            dir: &root,
            log: &log,
            scene: &scene,
            input: &input,
            events: &rx,
            reports: &tx,
            on_first_frame: &|_| true,
        };
        assert!(matches!(
            record_attempt(&session, &o, 0, cmd, None),
            Ok(Attempt::Cancelled)
        ));
        assert!(!root.join("take.json").exists());
    }

    #[test]
    fn a_cancelled_take_folder_goes_only_when_it_holds_startup_files() {
        let root = crate::scratch::Scratch::new("discard");
        let ours = root.join("Take-1-000");
        fs::create_dir(&ours).unwrap();
        for name in STARTUP_FILES {
            fs::write(ours.join(name), b"x").unwrap();
        }
        discard(&ours);
        assert!(!ours.exists());

        // A failed first attempt keeps the folder, its log included.
        let failed = root.join("Take-2-000");
        fs::create_dir(&failed).unwrap();
        fs::write(failed.join("capture.log"), b"floe fallback").unwrap();
        fs::write(failed.join("source-attempt-1.mkv"), b"partial").unwrap();
        discard(&failed);
        assert!(failed.join("capture.log").exists());
        assert!(failed.join("source-attempt-1.mkv").exists());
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
        assert!(state.on_first_frame(now));
        assert!(matches!(state, State::Recording(t) if t == now));
        let mut state = State::Finalizing;
        assert!(!state.on_first_frame(now));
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
