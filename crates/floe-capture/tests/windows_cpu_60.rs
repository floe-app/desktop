//! Real desktop, real Floe worker, real packaged FFmpeg. No synthetic source or GPU encoder.
#![cfg(windows)]
use floe_capture::{Recording, Settings, State};
use std::{
    fs,
    path::PathBuf,
    process::Command,
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

#[test]
#[ignore = "requires an interactive FHD Windows desktop; explicitly invoked by Windows CI"]
fn real_cpu_desktop_ten_seconds() {
    let dir = std::env::temp_dir().join(format!(
        "floe-ci-fhd-{}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    let settings = Settings {
        fps: 60,
        cpu_encoder: true,
        force_gdi: true,
        microphone: false,
        library: Some(dir.clone()),
        ..Settings::default()
    };
    let start = Instant::now();
    let rec = Recording::start(floe_core::Scene::default(), &settings).unwrap();
    let (take, rate) = loop {
        assert!(
            start.elapsed() < Duration::from_secs(50),
            "capture did not finalize; {dir:?}"
        );
        match rec.status() {
            State::Recording(origin) if origin.elapsed() >= Duration::from_secs(10) => rec.stop(),
            State::Saved(p, r) => break (p, r),
            State::Error(e) => panic!("{e}"),
            _ => {}
        }
        thread::sleep(Duration::from_millis(10));
    };
    assert_eq!(take.extension().unwrap(), "floe");
    let text = fs::read_to_string(take.join("capture.log")).unwrap();
    let summary = text.lines().last().unwrap();
    println!("{summary}");
    assert!(
        summary.contains("capture=gdigrab encoder=libx264") && summary.contains("dup_frames=0 ")
    );
    let val = |key: &str| {
        summary
            .split_whitespace()
            .find_map(|s| s.strip_prefix(key))
            .unwrap()
    };
    let duration: f64 = val("media_s=").parse().unwrap();
    assert!((9.5..=11.0).contains(&duration));
    let probe = std::env::var_os("FLOE_FFMPEG_DIR")
        .map(PathBuf::from)
        .map(|d| d.join("ffprobe.exe"))
        .unwrap_or_else(|| "ffprobe".into());
    let out = Command::new(probe)
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=width,height,nb_read_frames",
            "-of",
            "json",
        ])
        .arg(take.join("source.mkv"))
        .output()
        .unwrap();
    assert!(out.status.success());
    let info: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    let v = &info["streams"][0];
    assert_eq!(
        (v["width"].as_u64(), v["height"].as_u64()),
        (Some(1920), Some(1080)),
        "CI needs a 1920x1080 desktop"
    );
    let count: u64 = v["nb_read_frames"].as_str().unwrap().parse().unwrap();
    assert_eq!(count, val("frames=").parse::<u64>().unwrap());
    assert!(count > 0, "{summary}");
    // 57 fps (95% of 60) is the release gate on a real desktop. GitHub-hosted
    // Windows runners have 4 vCPUs and no GPU, and GDI capture reached about
    // 32 fps there, so hosted CI sets FLOE_CI_MIN_FPS=0 and keeps only the
    // functional checks. Leave it unset on an interactive self-hosted runner.
    let min_fps: f64 = match std::env::var("FLOE_CI_MIN_FPS") {
        Ok(s) => s.parse().unwrap(),
        Err(_) => 57.0,
    };
    if min_fps > 0.0 {
        let min_frames = (min_fps * 10.0).ceil() as u64;
        assert!(
            count >= min_frames && rate.fps.is_some_and(|f| f >= min_fps),
            "{summary}"
        );
    }
    drop(rec);
    fs::remove_dir_all(dir).unwrap();
}
