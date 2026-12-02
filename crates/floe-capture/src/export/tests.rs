use super::*;
use crate::{Settings, scratch::Scratch};

#[test]
fn cursor_hotspot_is_visible_on_the_last_desktop_pixel() {
    let scene = Scene::default();
    let layout = FrameLayout::new(8, 8, &scene);
    let source = vec![255; 8 * 8 * 4];
    let mut out = vec![0; source.len()];
    layout.compose(
        &source,
        Camera::IDENTITY,
        Some(Vec2::new(1., 1.)),
        1.,
        &mut out,
    );
    assert_eq!(&out[out.len() - 4..], &[24, 24, 24, 255]);
}

#[test]
fn full_bleed_matches_sampler_with_and_without_zoom_and_cursor() {
    let scene = Scene::default();
    let fast = FrameLayout::new(34, 26, &scene);
    assert!(fast.base.is_none());
    let mut reference = FrameLayout::new(34, 26, &scene);
    let source: Vec<_> = (0..34 * 26 * 4).map(|idx| (idx % 251) as u8).collect();
    // Force the general matte + viewport sampler even for an identity view.
    reference.base = Some(vec![0xff; source.len()]);
    for cam in [
        Camera::IDENTITY,
        Camera {
            center: Vec2::new(0.6, 0.4),
            scale: 2.,
        },
    ] {
        for cursor in [None, Some(Vec2::new(0.58, 0.4))] {
            let mut actual = vec![0; source.len()];
            let mut expected = actual.clone();
            fast.compose(&source, cam, cursor, 1., &mut actual);
            reference.compose(&source, cam, cursor, 1., &mut expected);
            assert_eq!(actual, expected);
        }
    }
}

#[test]
fn zoomed_frames_change_smoothly_as_the_camera_moves() {
    // A horizontal ramp: each source column is 4 levels brighter than the last.
    let (w, h) = (64, 36);
    let layout = FrameLayout::new(w, h, &Scene::default());
    let source: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let v = (i % w * 4) as u8;
            [v, v, v, 255]
        })
        .collect();
    let frame = |x: f32| {
        let mut out = vec![0; source.len()];
        let cam = Camera {
            center: Vec2::new(x, 0.5),
            scale: 2.,
        };
        layout.compose(&source, cam, None, 1., &mut out);
        out
    };
    // Pan by a tenth of an output pixel per frame. Nearest-pixel sampling would
    // make some pixels jump a whole source step (4 levels) between frames.
    let step = 0.1 / 2. / w as f32;
    let mut last = frame(0.4);
    for i in 1..40 {
        let next = frame(0.4 + i as f32 * step);
        let jump = last
            .iter()
            .zip(&next)
            .map(|(a, b)| a.abs_diff(*b))
            .max()
            .unwrap();
        assert!(jump <= 1, "frame {i} jumped {jump} levels");
        last = next;
    }
}

#[test]
fn a_camera_within_a_fraction_of_a_pixel_of_rest_draws_the_rest_view() {
    let scene = Scene {
        padding: 0.1,
        ..Scene::default()
    };
    let layout = FrameLayout::new(64, 36, &scene);
    let source: Vec<_> = (0..64 * 36 * 4).map(|i| (i * 7 % 251) as u8).collect();
    let draw = |cam| {
        let mut out = vec![0; source.len()];
        layout.compose(&source, cam, Some(Vec2::new(0.5, 0.5)), 1., &mut out);
        out
    };
    let settling = Camera {
        center: Vec2::new(0.5 + 1e-4, 0.5),
        scale: 1.0001,
    };
    assert!(draw(settling) == draw(Camera::IDENTITY));
    let moving = Camera {
        center: Vec2::new(0.5, 0.5),
        scale: 1.05,
    };
    assert!(draw(moving) != draw(Camera::IDENTITY));
}

struct TestTake(Scratch);
impl TestTake {
    fn new(label: &str) -> Self {
        let dir = Scratch::new(&format!("private-{label}"));
        fs::write(
            dir.join("take.json"),
            serde_json::to_vec(&Take {
                version: 1,
                scene: Scene::default(),
                pointer: Default::default(),
                duration: 1.0,
                fps: 30,
            })
            .unwrap(),
        )
        .unwrap();
        Self(dir)
    }
    fn jobs(&self) -> Vec<PathBuf> {
        fs::read_dir(self.0.join("renders"))
            .unwrap()
            .map(|e| e.unwrap().path())
            .collect()
    }
    fn logs(&self, job: &Path, outcome: &str) -> (String, String) {
        let read = |file| {
            let log = fs::read_to_string(job.join(file)).unwrap();
            assert!(!log.contains("floe-private-"), "{log}");
            assert!(
                log.contains(outcome) && log.contains("export_elapsed_ms="),
                "{log}"
            );
            log
        };
        (read("decode.log"), read("render.log"))
    }
}
#[test]
fn real_export_then_truncated_decode_keeps_source_and_last_export() {
    let take = TestTake::new("truncated");
    let src = take.0.join("source.mkv");
    assert!(
        program("ffmpeg")
            .current_dir(&take.0)
            .args([
                "-v",
                "error",
                "-nostdin",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=128x72:rate=30:duration=1",
                "-c:v",
                "ffv1",
                "-threads",
                "1",
                "source.mkv"
            ])
            .status()
            .unwrap()
            .success()
    );
    let original = fs::read(&src).unwrap();
    let good = export(&take.0, None, &Settings::default()).unwrap();
    assert_eq!(fs::read(&src).unwrap(), original);
    let published = fs::read(&good).unwrap();
    let verified = program("ffprobe")
        .args([
            "-v",
            "error",
            "-count_frames",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=nb_read_frames",
            "-of",
            "csv=p=0",
        ])
        .arg(&good)
        .output()
        .unwrap();
    assert!(verified.status.success());
    assert_eq!(String::from_utf8(verified.stdout).unwrap().trim(), "30");
    let good_job = good.parent().unwrap();
    let (decode, render) = take.logs(good_job, "export_status=success");
    assert!(
        decode.contains("frames_decoded=30 ") && decode.contains("input_size=128x72"),
        "{decode}"
    );
    assert!(
        render.contains("frames_submitted=30 ") && render.contains("codec=libx264"),
        "{render}"
    );

    let truncated = &original[..original.len() / 2];
    fs::write(&src, truncated).unwrap();
    export(&take.0, None, &Settings::default()).unwrap_err();
    let bad_job = take.jobs().into_iter().find(|p| p != good_job).unwrap();
    let (decode, render) = take.logs(&bad_job, "export_status=failed");
    assert!(
        decode.contains("expected_frames_approx=30") && !decode.contains("frames_decoded=30 "),
        "{decode}"
    );
    assert!(
        decode
            .lines()
            .any(|line| !line.starts_with("floe decode:") && !line.trim().is_empty()),
        "FFmpeg stderr missing: {decode}"
    );
    assert!(render.contains("error=") && !bad_job.join("Floe.mp4").exists());
    assert_eq!(fs::read(good).unwrap(), published);
    assert_eq!(fs::read(src).unwrap(), truncated);
}

#[test]
fn failed_probes_log_stderr_for_invalid_and_missing_media() {
    for data in [None, Some(b"not a movie".as_slice())] {
        let take = TestTake::new("probe");
        let src = take.0.join("source.mkv");
        if let Some(bytes) = data {
            fs::write(&src, bytes).unwrap();
        }
        export(&take.0, None, &Settings::default()).unwrap_err();
        let job = &take.jobs()[0];
        let (decode, render) = take.logs(job, "export_status=failed stage=probe");
        assert!(
            decode
                .lines()
                .any(|line| !line.starts_with("floe decode:") && line.contains("source.mkv")),
            "ffprobe stderr missing: {decode}"
        );
        assert!(decode.contains("frames_decoded=0 ") && render.contains("frames_submitted=0 "));
        assert!(!job.join("Floe.mp4").exists());
        assert_eq!(fs::read(src).ok().as_deref(), data);
    }
}

#[test]
fn unreadable_metadata_logs_without_echoing_metadata_or_touching_source() {
    let take = TestTake::new("metadata");
    let metadata = br#"{"version":"sensitive metadata"}"#;
    fs::write(take.0.join("take.json"), metadata).unwrap();
    fs::write(take.0.join("source.mkv"), b"leave untouched").unwrap();
    export(&take.0, None, &Settings::default()).unwrap_err();
    let job = &take.jobs()[0];
    let (decode, render) = take.logs(job, "export_status=failed stage=metadata");
    assert!(render.contains("Invalid take.json") && !render.contains("sensitive metadata"));
    assert!(decode.contains("frames_decoded=0 ") && !decode.contains("sensitive metadata"));
    assert_eq!(fs::read(take.0.join("take.json")).unwrap(), metadata);
    assert_eq!(
        fs::read(take.0.join("source.mkv")).unwrap(),
        b"leave untouched"
    );
    assert!(!job.join("Floe.mp4").exists());
}

#[test]
fn output_size_fits_the_chosen_resolution_without_upscaling() {
    use render::output_size;
    assert_eq!(output_size(3840, 2160, Some((1920, 1080))), (1920, 1080));
    assert_eq!(output_size(3840, 2160, Some((1280, 720))), (1280, 720));
    assert_eq!(output_size(1280, 720, Some((2560, 1440))), (1280, 720));
    assert_eq!(output_size(5120, 1440, Some((1920, 1080))), (1920, 540));
    assert_eq!(output_size(3841, 2161, None), (3840, 2160));
}

#[test]
fn export_keeps_take_rate_settings_and_a_longer_microphone_track() {
    let take = TestTake::new("audio");
    let mut meta: Take =
        serde_json::from_slice(&fs::read(take.0.join("take.json")).unwrap()).unwrap();
    meta.fps = 60;
    fs::write(take.0.join("take.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    // The microphone track runs 0.25 s past the video; validation must use the video length.
    assert!(
        program("ffmpeg")
            .current_dir(&take.0)
            .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x180:rate=60:duration=1")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:duration=1.25"])
            .args(["-c:v", "ffv1", "-c:a", "aac", "-threads", "1", "source.mkv"])
            .status()
            .unwrap()
            .success()
    );
    let settings = Settings {
        resolution: crate::Resolution::P720,
        quality: crate::Quality::Standard,
        ..Settings::default()
    };
    let output = export(&take.0, None, &settings).unwrap();
    let streams = program("ffprobe")
        .args(["-v", "error", "-count_frames", "-show_entries"])
        .args([
            "stream=codec_type,width,height,nb_read_frames",
            "-of",
            "csv=p=0",
        ])
        .arg(&output)
        .output()
        .unwrap();
    let text = String::from_utf8(streams.stdout).unwrap();
    assert!(text.lines().any(|l| l == "video,320,180,60"), "{text}");
    assert!(text.lines().any(|l| l.starts_with("audio")), "{text}");
    let (_, render) = take.logs(output.parent().unwrap(), "export_status=success");
    assert!(
        render.contains("fps=60 ") && render.contains("crf=24 ") && render.contains("audio=true"),
        "{render}"
    );
}

#[test]
fn frames_are_read_whole_and_interrupted_reads_are_retried() {
    /// Fails the first read with `Interrupted`, then reads from `data`.
    struct Flaky<'a>(bool, &'a [u8]);
    impl Read for Flaky<'_> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if std::mem::take(&mut self.0) {
                return Err(io::ErrorKind::Interrupted.into());
            }
            self.1.read(buf)
        }
    }
    let mut frame = [0; 4];
    let mut frames = Flaky(true, b"abcdefgh");
    assert!(render::next_frame(&mut frames, &mut frame).unwrap());
    assert_eq!(&frame, b"abcd");
    assert!(render::next_frame(&mut frames, &mut frame).unwrap());
    assert_eq!(&frame, b"efgh");
    assert!(!render::next_frame(&mut frames, &mut frame).unwrap());
    let error = render::next_frame(&mut Flaky(false, b"ab"), &mut frame).unwrap_err();
    assert!(
        error.to_string().starts_with("Incomplete raw frame: "),
        "{error}"
    );
}
