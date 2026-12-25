//! Playback delivers every frame from the start point to the end of the take, in order.
use floe_capture::{Next, Playback, Settings, Take, export, thumbnail};
use floe_core::Trim;
use std::{
    env, fs,
    path::PathBuf,
    process::Command,
    sync::atomic::{AtomicU32, Ordering},
    thread,
    time::{Duration, Instant, SystemTime},
};

/// Tests run in parallel and a clock tick can be coarser than their start times, so
/// every scratch folder also takes a number of its own.
static NEXT: AtomicU32 = AtomicU32::new(0);

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A one-second 30 fps take of 160x90.
fn take() -> Scratch {
    let n = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = Scratch(env::temp_dir().join(format!(
        "Floe playback {}-{n}-{}.floe",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    fs::create_dir(&dir.0).unwrap();
    let status = Command::new("ffmpeg")
        .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
        .arg("testsrc=s=160x90:r=30:d=1")
        .args(["-c:v", "libx264", "-threads", "1"])
        .arg(dir.0.join("source.mkv"))
        .status()
        .expect("CI requires FFmpeg with libx264");
    assert!(status.success());
    fs::write(
        dir.0.join("take.json"),
        include_bytes!("fixtures/alpha-pack-ice.json"),
    )
    .unwrap();
    dir
}

/// The look saved with the fixture take.
fn scene() -> floe_core::Scene {
    serde_json::from_slice::<Take>(include_bytes!("fixtures/alpha-pack-ice.json"))
        .unwrap()
        .scene
}

/// Every frame until playback ends, with a deadline so a stuck decoder fails the test.
fn drain<T: Send + 'static>(playback: &Playback<T>) -> Result<Vec<T>, std::io::Error> {
    let deadline = Instant::now() + Duration::from_secs(30);
    let mut frames = Vec::new();
    loop {
        match playback.next() {
            Next::Frame(frame) => frames.push(frame),
            Next::Pending => {
                assert!(Instant::now() < deadline, "playback stalled");
                thread::sleep(Duration::from_millis(2));
            }
            Next::Ended => return Ok(frames),
            Next::Failed(e) => return Err(e),
        }
    }
}

#[test]
fn plays_every_frame_from_the_start_point_to_the_end() {
    let dir = take();
    let scene = scene();
    let playback = Playback::start(&dir.0, &scene, 0.5, (160, 90), |frame| {
        Ok((frame.time, frame.width, frame.height, frame.rgba.len()))
    });
    let frames = drain(&playback).unwrap();
    assert_eq!(frames.len(), 15, "frames 15..=29 of a 30-frame take");
    for (k, &(time, w, h, len)) in frames.iter().enumerate() {
        assert!(
            (time - (15 + k) as f64 / 30.).abs() < 1e-9,
            "frame {k} at {time}"
        );
        assert_eq!((w, h), (160, 90));
        assert_eq!(len, 160 * 90 * 4);
    }
}

#[test]
fn a_missing_take_fails_instead_of_ending_quietly() {
    let dir = take();
    fs::remove_file(dir.0.join("source.mkv")).unwrap();
    let scene = scene();
    let playback = Playback::start(&dir.0, &scene, 0., (160, 90), Ok);
    assert!(drain(&playback).is_err());
}

#[test]
fn dropping_playback_stops_it() {
    let dir = take();
    let scene = scene();
    let playback = Playback::start(&dir.0, &scene, 0., (160, 90), Ok);
    drop(playback);
    // The decoder thread notices on its next frame; the take can then be removed.
    thread::sleep(Duration::from_millis(200));
}

#[test]
fn thumbnails_fit_the_box_and_keep_the_source_shape() {
    let dir = take();
    let frame = thumbnail(&dir.0, (64, 36)).unwrap();
    assert_eq!((frame.width, frame.height), (64, 36));
    assert_eq!(frame.rgba.len(), 64 * 36 * 4);
    assert!(
        (frame.time - 0.5).abs() < 1e-9,
        "halfway through a one-second take"
    );
    let small = thumbnail(&dir.0, (40, 40)).unwrap();
    assert_eq!(
        (small.width, small.height),
        (40, 22),
        "16:9 inside a square"
    );
}

#[test]
fn playback_stays_inside_the_trim() {
    let dir = take();
    let mut scene = scene();
    scene.trim = Some(Trim {
        start: 0.2,
        end: 0.6,
    });
    let playback = Playback::start(&dir.0, &scene, 0., (160, 90), |frame| Ok(frame.time));
    let times = drain(&playback).unwrap();
    assert_eq!(times.len(), 12, "frames 6..=17 of a 30 fps take");
    assert!((times[0] - 0.2).abs() < 1e-9);
    assert!(times.iter().all(|&t| t < 0.6));
}

#[test]
fn a_trimmed_export_holds_only_the_kept_span() {
    let dir = take();
    let path = dir.0.join("take.json");
    let mut json: serde_json::Value = serde_json::from_slice(&fs::read(&path).unwrap()).unwrap();
    json["scene"]["trim"] = serde_json::json!({"start": 0.2, "end": 0.7});
    fs::write(&path, serde_json::to_vec(&json).unwrap()).unwrap();
    let output = export(&dir.0, None, &Settings::default()).unwrap();
    assert!(output.starts_with(dir.0.join("renders")));
    assert!(output.parent().unwrap().extension().is_none());
    let probed = Command::new("ffprobe")
        .args(["-v", "error", "-count_frames", "-select_streams", "v:0"])
        .args(["-show_entries", "stream=nb_read_frames", "-of", "csv=p=0"])
        .arg(&output)
        .output()
        .unwrap();
    let frames: u32 = String::from_utf8_lossy(&probed.stdout)
        .trim()
        .parse()
        .unwrap();
    assert_eq!(frames, 15, "half a second at 30 fps");
}
