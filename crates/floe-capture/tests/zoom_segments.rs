//! The studio's zoom track shows the segments export plans from a take's clicks.
use floe_capture::{Take, zoom_segments};
use std::{
    env, fs,
    path::PathBuf,
    sync::atomic::{AtomicU32, Ordering},
    time::SystemTime,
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

/// A ten-second take with left clicks at `clicks` seconds.
fn take(clicks: &[f64]) -> (Scratch, Take) {
    let n = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = Scratch(env::temp_dir().join(format!(
        "floe-zoom-{}-{n}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    )));
    fs::create_dir(&dir.0).unwrap();
    let mut json: serde_json::Value =
        serde_json::from_slice(include_bytes!("fixtures/alpha-pack-ice.json")).unwrap();
    json["duration"] = 10.0.into();
    json["pointer"]["samples"] = serde_json::json!([
        {"t": 0.0, "pos": {"x": 0.2, "y": 0.2}},
        {"t": 10.0, "pos": {"x": 0.8, "y": 0.8}}
    ]);
    json["pointer"]["clicks"] = clicks
        .iter()
        .map(|&t| serde_json::json!({"t": t, "pos": {"x": 0.5, "y": 0.5}, "button": "left"}))
        .collect();
    fs::write(dir.0.join("take.json"), serde_json::to_vec(&json).unwrap()).unwrap();
    let take = serde_json::from_value(json).unwrap();
    (dir, take)
}

#[test]
fn clicks_far_apart_make_separate_segments_inside_the_take() {
    let (dir, take) = take(&[2.0, 7.0]);
    let segments = zoom_segments(&dir.0, &take.scene).unwrap();
    assert_eq!(segments.len(), 2);
    for (segment, click) in segments.iter().zip([2.0, 7.0]) {
        assert!(segment.start < click && click < segment.end, "{segment:?}");
        assert!(segment.start >= 0. && segment.end <= 10.);
        assert_eq!(segment.scale, take.scene.zoom.scale);
    }
}

#[test]
fn no_segments_without_clicks_or_with_zoom_off() {
    let (dir, take) = take(&[]);
    assert!(zoom_segments(&dir.0, &take.scene).unwrap().is_empty());
    let (dir, mut take) = self::take(&[3.0]);
    take.scene.zoom.enabled = false;
    assert!(zoom_segments(&dir.0, &take.scene).unwrap().is_empty());
}
