//! Explicit, local-only full-desktop capture. Each take has an exclusive directory.
mod capabilities;
mod capture_command;
mod capture_progress;
mod monitor;
pub use monitor::{Monitor, monitors};
mod export;
pub mod settings;
pub use export::{PreviewFrame, backdrop, export, preview, source_size};
pub use settings::{FRAME_RATES, Quality, Resolution, Settings};
#[cfg(any(windows, test))]
mod windows_pointer;
#[cfg(windows)]
mod windows_timing;
use floe_core::{CursorSample, CursorTrack, Scene};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufReader, BufWriter, Write},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{Arc, Mutex, mpsc},
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

/// Non-destructive metadata. The source file is always next to this document.
#[derive(Serialize, Deserialize)]
pub struct Take {
    pub version: u32,
    pub scene: Scene,
    pub pointer: CursorTrack,
    pub duration: f64,
    /// Recorded frames per second. Takes from 0.3 and earlier were always 30.
    #[serde(default = "Take::legacy_fps")]
    pub fps: u32,
}
impl Take {
    fn legacy_fps() -> u32 {
        30
    }
    /// The recorded rate, guarding against hand-edited metadata.
    pub fn frame_rate(&self) -> u32 {
        checked_rate(self.fps)
    }
}
fn checked_rate(fps: u32) -> u32 {
    if (1..=240).contains(&fps) {
        fps
    } else {
        Take::legacy_fps()
    }
}
/// Length and recorded rate of a take, for listing it. Only `take.json` is read; the
/// scene and pointer track are skipped and nothing is written.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TakeInfo {
    pub duration: f64,
    pub fps: u32,
}
pub fn take_info(dir: &Path) -> io::Result<TakeInfo> {
    #[derive(Deserialize)]
    struct Head {
        version: u32,
        duration: f64,
        #[serde(default = "Take::legacy_fps")]
        fps: u32,
    }
    let head: Head =
        serde_json::from_reader(BufReader::new(fs::File::open(dir.join("take.json"))?))?;
    if head.version != 1 {
        return Err(err("Unsupported take format"));
    }
    Ok(TakeInfo {
        duration: head.duration,
        fps: checked_rate(head.fps),
    })
}
/// When a take started, from the `Take-<unix millis>-<n>` name its directory gets on
/// creation. `None` for directories named any other way.
pub fn take_started(dir: &Path) -> Option<SystemTime> {
    let name = dir.file_name()?.to_str()?;
    let millis = name
        .strip_prefix("Take-")?
        .split('-')
        .next()?
        .parse()
        .ok()?;
    UNIX_EPOCH.checked_add(Duration::from_millis(millis))
}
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

pub fn source_label() -> &'static str {
    if cfg!(windows) {
        "Windows desktop"
    } else if cfg!(target_os = "macos") {
        "Mac display 1 (experimental)"
    } else if cfg!(target_os = "linux") {
        "X11 desktop"
    } else {
        "Preview only"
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
/// `FLOE_LIBRARY`, otherwise `Videos/Floe`. [`Settings::library`] adds the chosen folder.
pub fn default_library() -> io::Result<PathBuf> {
    if let Some(p) = std::env::var_os("FLOE_LIBRARY") {
        return Ok(p.into());
    }
    dirs::video_dir()
        .or_else(|| dirs::home_dir().map(|h| h.join("Videos")))
        .map(|p| p.join("Floe"))
        .ok_or_else(|| {
            io::Error::other("No videos directory. Set FLOE_LIBRARY to a writable directory.")
        })
}
fn fresh_dir(root: &Path) -> io::Result<PathBuf> {
    fs::create_dir_all(root)?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    for n in 0..1000 {
        let p = root.join(format!("Take-{millis}-{n:03}"));
        match fs::create_dir(&p) {
            Ok(()) => return Ok(p),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => (),
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("Could not reserve a new take"))
}
/// Release packages ship `ffmpeg` and `ffprobe` with Floe, so nobody has to install them.
/// Search order: `FLOE_FFMPEG_DIR`, the folder of the Floe executable (Windows zip/MSI,
/// macOS app bundle), `../lib/floe` next to it (Linux packages and AppImage), then `PATH`.
fn tool(name: &str) -> PathBuf {
    let mut dirs = Vec::new();
    if let Some(dir) = std::env::var_os("FLOE_FFMPEG_DIR") {
        dirs.push(PathBuf::from(dir));
    }
    if let Some(exe_dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        let packaged = exe_dir.join("..").join("lib").join("floe");
        dirs.extend([exe_dir, packaged]);
    }
    bundled(name, &dirs).unwrap_or_else(|| PathBuf::from(name))
}
fn bundled(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    let file = format!("{name}{}", std::env::consts::EXE_SUFFIX);
    dirs.iter()
        .map(|dir| dir.join(&file))
        .find(|path| path.is_file())
}
/// Avoid a flashing console window for each child on Windows. No shell interprets arguments.
pub(crate) fn program(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(tool(name));
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x08000000);
    }
    c
}
/// Reap even if a later pipe operation fails.
struct Process(Child);
impl Drop for Process {
    fn drop(&mut self) {
        if !matches!(self.0.try_wait(), Ok(Some(_))) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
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

fn err(text: impl ToString) -> io::Error {
    io::Error::other(text.to_string())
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
            &dir,
            &log,
            &scene,
            &input,
            &options,
            &events,
            reports.clone(),
            attempt,
            &on_first_frame,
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
fn record_attempt(
    dir: &Path,
    log: &Path,
    scene: &Scene,
    input: &capture_command::Input,
    options: &capture_command::Options,
    events: &mpsc::Receiver<CaptureEvent>,
    reports: mpsc::Sender<CaptureEvent>,
    attempt: u8,
    on_first_frame: &impl Fn(Instant),
    mut c: Command,
) -> io::Result<Attempt> {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // creation_flags replaces the previous value: retain CREATE_NO_WINDOW.
        c.creation_flags(0x08000000 | 0x00008000); // ABOVE_NORMAL_PRIORITY_CLASS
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
    let temp = dir.join("take.partial.json");
    {
        let mut out = BufWriter::new(fs::File::create(&temp)?);
        serde_json::to_writer(&mut out, &take)?;
        out.flush()?;
    }
    fs::rename(temp, dir.join("take.json"))?;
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
    #[cfg(unix)]
    #[test]
    fn early_failure_preserves_source_retries_only_once_and_honors_stop() {
        let root = fresh_dir(&std::env::temp_dir()).unwrap();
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
            record_attempt(
                &root,
                &log,
                &scene,
                &input,
                &o,
                &rx,
                tx,
                attempt,
                &|_| {},
                cmd,
            )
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
        fs::remove_dir_all(root).unwrap();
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

    use super::*;
    use floe_core::{MouseButton, Vec2};

    #[test]
    fn bundled_tools_win_in_search_order() {
        let n = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let root = std::env::temp_dir().join(format!("floe-tools-{}-{n}", std::process::id()));
        let (first, second) = (root.join("first"), root.join("second"));
        fs::create_dir_all(&first).unwrap();
        fs::create_dir_all(&second).unwrap();
        let file = format!("ffprobe{}", std::env::consts::EXE_SUFFIX);
        fs::write(second.join(&file), b"").unwrap();
        let dirs = [first.clone(), second.clone()];
        assert_eq!(bundled("ffprobe", &dirs), Some(second.join(&file)));
        fs::write(first.join(&file), b"").unwrap();
        assert_eq!(bundled("ffprobe", &dirs), Some(first.join(&file)));
        assert_eq!(bundled("ffmpeg", &dirs), None);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn take_start_comes_from_the_directory_name() {
        let root = fresh_dir(&std::env::temp_dir()).unwrap();
        let started = take_started(&root).unwrap();
        let age = SystemTime::now().duration_since(started).unwrap();
        assert!(age < Duration::from_secs(60));
        fs::remove_dir_all(&root).unwrap();
        assert_eq!(
            take_started(Path::new("library/Take-1764500000000-002")),
            UNIX_EPOCH.checked_add(Duration::from_millis(1_764_500_000_000))
        );
        for other in ["library/renders", "library/Take-", "library/Take-soon-000"] {
            assert_eq!(take_started(Path::new(other)), None);
        }
    }

    #[test]
    fn take_info_reads_length_and_rate_without_the_pointer_track() {
        let root = fresh_dir(&std::env::temp_dir()).unwrap();
        let write = |json: &str| fs::write(root.join("take.json"), json).unwrap();
        write(r#"{"version":1,"scene":{},"pointer":{"samples":[]},"duration":42.5,"fps":60}"#);
        assert_eq!(
            take_info(&root).unwrap(),
            TakeInfo {
                duration: 42.5,
                fps: 60
            }
        );
        write(r#"{"version":1,"duration":3.0}"#);
        assert_eq!(take_info(&root).unwrap().fps, 30);
        write(r#"{"version":1,"duration":3.0,"fps":0}"#);
        assert_eq!(take_info(&root).unwrap().fps, 30);
        write(r#"{"version":2,"duration":3.0}"#);
        assert!(take_info(&root).is_err());
        fs::remove_dir_all(&root).unwrap();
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
