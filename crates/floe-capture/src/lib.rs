//! Explicit, local-only full-desktop capture. Each take has an exclusive directory.
mod export;
pub use export::{PreviewFrame, backdrop, export, preview};
#[cfg(windows)]
mod windows_pointer;
use floe_core::{CursorSample, CursorTrack, Scene};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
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
}
#[derive(Clone, Debug)]
pub enum State {
    Starting,
    Recording(Instant),
    Finalizing,
    Saved(PathBuf),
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
pub fn library() -> io::Result<PathBuf> {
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
/// Avoid a flashing console window for each child on Windows. No shell interprets arguments.
pub(crate) fn program(name: &str) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(name);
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
            .filter(|l| !l.trim().is_empty())
            .last()
            .unwrap_or("")
            .chars()
            .take(220)
            .collect())
    })()
    .unwrap_or_default()
}

/// UI polls a cheap snapshot; the worker owns both the encoder and the stop deadline.
pub struct Recording {
    state: Arc<Mutex<State>>,
    stop: mpsc::Sender<()>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Recording {
    pub fn start(scene: Scene) -> io::Result<Self> {
        if !supported() {
            return Err(err(
                "Capture is unavailable in this session. Use native Windows, macOS or X11. Scene preview is available here.",
            ));
        }
        let root = library()?;
        let (stop, rx) = mpsc::channel();
        let state = Arc::new(Mutex::new(State::Starting));
        let shared = state.clone();
        let worker = thread::Builder::new()
            .name("floe-capture".into())
            .spawn(move || {
                let result = record(&root, scene, rx, |origin| {
                    shared.lock().unwrap().on_first_frame(origin)
                });
                *shared.lock().unwrap() = match result {
                    Ok(dir) => State::Saved(dir),
                    Err(e) => State::Error(e.to_string()),
                };
            })?;
        Ok(Self {
            state,
            stop,
            worker: Some(worker),
        })
    }
    pub fn status(&self) -> State {
        self.state.lock().unwrap().clone()
    }
    pub fn stop(&self) {
        let mut s = self.state.lock().unwrap();
        if matches!(*s, State::Starting | State::Recording(_)) {
            *s = State::Finalizing;
            let _ = self.stop.send(());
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
    stop: mpsc::Receiver<()>,
    on_first_frame: impl Fn(Instant),
) -> io::Result<PathBuf> {
    let dir = fresh_dir(root)?;
    let log = dir.join("capture.log");
    let mut c = program("ffmpeg");
    c.args([
        "-hide_banner",
        "-loglevel",
        "error",
        "-n",
        "-stats_period",
        "0.1",
        "-progress",
        "pipe:1",
    ]);
    if cfg!(windows) {
        c.args([
            "-f",
            "gdigrab",
            "-framerate",
            "30",
            "-draw_mouse",
            "0",
            "-i",
            "desktop",
        ]);
    } else if cfg!(target_os = "macos") {
        c.args([
            "-f",
            "avfoundation",
            "-capture_cursor",
            "1",
            "-framerate",
            "30",
            "-i",
            "Capture screen 0:none",
        ]);
    } else {
        c.args([
            "-f",
            "x11grab",
            "-framerate",
            "30",
            "-draw_mouse",
            "1",
            "-i",
        ])
        .arg(std::env::var_os("DISPLAY").ok_or_else(|| err("No X11 display"))?);
    }
    let start = Instant::now();
    let mut child = Process(
        c.args([
            "-an",
            "-vf",
            "pad=ceil(iw/2)*2:ceil(ih/2)*2",
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-crf",
            "17",
            "-pix_fmt",
            "yuv420p",
            "-threads",
            "4",
        ])
        .arg(dir.join("source.mkv"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(fs::File::create(&log)?)
        .spawn()
        .map_err(|e| {
            err(format!(
                "Could not start FFmpeg ({e}). Install ffmpeg with libx264 on PATH."
            ))
        })?,
    );
    // Use media-time reports, not process creation, as the approximate pointer clock origin.
    let (time_tx, time_rx) = mpsc::channel();
    let pipe = child.0.stdout.take().unwrap();
    thread::spawn(move || {
        let mut first = true;
        for line in BufReader::new(pipe).lines().map_while(Result::ok) {
            if first
                && let Some(us) = line
                    .strip_prefix("out_time_us=")
                    .and_then(|s| s.parse::<u64>().ok())
                    .filter(|t| *t > 0)
            {
                let _ = time_tx.send((Instant::now(), Duration::from_micros(us)));
                first = false;
            }
        }
    });
    let mut pointer = CursorTrack::new();
    #[cfg(windows)]
    let mut sampler = windows_pointer::PointerSampler::new();
    let mut origin = None;
    let mut stopping = None;
    loop {
        if let Ok((now, t)) = time_rx.try_recv() {
            let o = now.checked_sub(t).unwrap_or(start).max(start);
            origin = Some(o);
            if stopping.is_none() {
                on_first_frame(o);
            }
        }
        if stopping.is_none() {
            #[cfg(windows)]
            if let Some((x, y, click)) = sampler.sample() {
                let t = start.elapsed().as_secs_f64();
                let p = floe_core::Vec2::new(x, y);
                pointer.push_sample(t, p);
                if click {
                    pointer.push_click(t, p, floe_core::MouseButton::Left)
                }
            }
            if stop.try_recv().is_ok() {
                if let Some(mut stdin) = child.0.stdin.take() {
                    let _ = stdin.write_all(b"q\n");
                }
                stopping = Some(Instant::now());
            }
        }
        if let Some(status) = child.0.try_wait()? {
            if !status.success() || stopping.is_none() {
                return Err(err(format!(
                    "Capture ended: {}. Files: {}",
                    log_tail(&log),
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
        thread::sleep(Duration::from_millis(12));
    }
    let probe = export::probe(&dir.join("source.mkv"))?;
    let offset = origin.unwrap_or(start).duration_since(start).as_secs_f64();
    trim_pointer(&mut pointer, offset, probe.duration);
    let take = Take {
        version: 1,
        scene,
        pointer,
        duration: probe.duration,
    };
    let temp = dir.join("take.partial.json");
    serde_json::to_writer(fs::File::create(&temp)?, &take)?;
    fs::rename(temp, dir.join("take.json"))?;
    Ok(dir)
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
