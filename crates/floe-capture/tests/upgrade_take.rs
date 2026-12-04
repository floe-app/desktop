//! An on-disk version-1 take stays readable and export never migrates it in place.
use floe_capture::{Settings, Take, TakeInfo, export, preview, source_size, take_info};
use floe_core::Scene;
use std::{env, fs, path::PathBuf, process::Command, time::SystemTime};

struct Scratch(PathBuf);
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn alpha_take_opens_and_exports_without_rewriting_the_original() {
    let n = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = Scratch(env::temp_dir().join(format!("floe-legacy-{}-{n}", std::process::id())));
    fs::create_dir(&dir.0).unwrap();
    let src = dir.0.join("source.mkv");
    let status = Command::new("ffmpeg")
        .args([
            "-v",
            "error",
            "-nostdin",
            "-f",
            "lavfi",
            "-i",
            "color=c=white:s=160x90:r=30:d=1",
            "-c:v",
            "libx264",
            "-threads",
            "1",
        ])
        .arg(&src)
        .status()
        .expect("CI requires FFmpeg with libx264");
    assert!(status.success());
    let original = fs::read(&src).unwrap();
    let metadata = include_bytes!("fixtures/alpha-pack-ice.json");
    let json = dir.0.join("take.json");
    fs::write(&json, metadata).unwrap();
    let old: Take = serde_json::from_slice(metadata).unwrap();
    assert_eq!(
        take_info(&dir.0).unwrap(),
        TakeInfo {
            duration: 1.0,
            fps: 30
        }
    );
    assert_eq!(source_size(&dir.0).unwrap(), (160, 90));
    let old_frame = preview(&dir.0, &old.scene, 1., (960, 540)).unwrap();
    let clean = Scene::default();
    let new_frame = preview(&dir.0, &clean, 1., (960, 540)).unwrap();
    assert!(
        old_frame.rgba[0] < 245,
        "old padding is visible when rendering the original scene"
    );
    assert!(
        new_frame.rgba[..3].iter().all(|v| *v >= 245),
        "clean framing has no visible matte"
    );
    assert!(
        new_frame.rgba.as_chunks::<4>().0.iter().any(|v| v[0] < 40),
        "the captured pointer is still rendered"
    );
    let output = export(&dir.0, Some(clean), &Settings::default()).unwrap();
    assert!(output.starts_with(dir.0.join("renders")) && output.is_file());
    assert_eq!(fs::read(src).unwrap(), original);
    assert_eq!(fs::read(json).unwrap(), metadata);
}

#[test]
fn takes_without_a_frame_rate_were_recorded_at_30_fps() {
    let old: Take = serde_json::from_slice(include_bytes!("fixtures/alpha-pack-ice.json")).unwrap();
    assert_eq!((old.fps, old.frame_rate()), (30, 30));
}
