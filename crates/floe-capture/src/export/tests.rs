use super::*;
use crate::{Settings, scratch::Scratch};
use std::ops::ControlFlow;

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
fn shown_clicks_draw_a_ring_that_fades_out() {
    let (w, h) = (160, 90);
    let mut pointer = CursorTrack::new();
    pointer.push_sample(0., Vec2::new(0.5, 0.5));
    pointer.push_sample(2., Vec2::new(0.5, 0.5));
    pointer.push_click(1., Vec2::new(0.5, 0.5), floe_core::MouseButton::Left);
    let source = vec![128; w * h * 4];
    let frame = |click_ripple: bool, t: f64| {
        let mut scene = Scene::default();
        scene.cursor.click_ripple = click_ripple;
        let motion = Motion::new(&pointer, &scene, 2., 2., 30.);
        let mut out = vec![0; source.len()];
        FrameLayout::new(w, h, &scene).compose_frame(&source, &motion, t, 1., &mut out);
        out
    };
    assert!(
        frame(true, 1.15) != frame(false, 1.15),
        "a ring after the click"
    );
    assert!(
        frame(true, 0.9) == frame(false, 0.9),
        "no ring before the click"
    );
    assert!(frame(true, 1.9) == frame(false, 1.9), "the ring is gone");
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

#[test]
fn a_larger_source_is_averaged_not_skipped() {
    // One-pixel stripes at twice the output size. Skipping every other source
    // column would show solid black or white (and flip as the camera moves);
    // averaging shows mid grey.
    let (w, h) = (64, 36);
    let layout = FrameLayout::new(w, h, &Scene::default()).with_source(2 * w, 2 * h);
    let source: Vec<u8> = (0..4 * w * h)
        .flat_map(|i| {
            let v = if i % 2 == 0 { 0 } else { 255 };
            [v, v, v, 255]
        })
        .collect();
    let mut out = vec![0; w * h * 4];
    layout.compose(&source, Camera::IDENTITY, None, 1., &mut out);
    // The outermost columns repeat the edge source pixel, so skip them.
    for (i, px) in out.chunks(4).enumerate() {
        assert_eq!(px[3], 255);
        if (2..w - 2).contains(&(i % w)) {
            assert!((118..=137).contains(&px[0]), "pixel {i}: {px:?}");
        }
    }
}

#[test]
fn fine_detail_keeps_its_contrast_at_every_sub_pixel_offset() {
    // Two-pixel stripes, slightly zoomed, panned across one source pixel in
    // tenths. Bilinear lost about a third of the contrast at half-pixel
    // offsets, so text pulsed soft and sharp while the camera crept.
    let (w, h) = (64, 36);
    let layout = FrameLayout::new(w, h, &Scene::default());
    let source: Vec<u8> = (0..w * h)
        .flat_map(|i| {
            let v = if i % w / 2 % 2 == 0 { 0 } else { 255 };
            [v, v, v, 255]
        })
        .collect();
    let contrast = |offset: f32| {
        let cam = Camera {
            center: Vec2::new(0.5 + offset / w as f32, 0.5),
            scale: 1.02,
        };
        let mut out = vec![0; source.len()];
        layout.compose(&source, cam, None, 1., &mut out);
        let row = &out[(h / 2 * w + 8) * 4..(h / 2 * w + w - 8) * 4];
        let values: Vec<u8> = row.chunks(4).map(|px| px[0]).collect();
        // Mean absolute step between neighbours: high when stripes are crisp.
        values
            .windows(2)
            .map(|p| p[0].abs_diff(p[1]) as f32)
            .sum::<f32>()
            / values.len() as f32
    };
    let levels: Vec<f32> = (0..10).map(|i| contrast(i as f32 / 10.)).collect();
    let (lo, hi) = levels
        .iter()
        .fold((f32::MAX, 0f32), |(lo, hi), &v| (lo.min(v), hi.max(v)));
    assert!(
        lo > 0.8 * hi,
        "contrast pulses between {lo} and {hi}: {levels:?}"
    );
}

#[test]
fn decode_size_feeds_the_zoom_without_exceeding_the_source() {
    use render::decode_size;
    let mut scene = Scene::default();
    scene.zoom.enabled = true;
    scene.zoom.scale = 2.0;
    assert_eq!(decode_size(3840, 2160, 1920, 1080, &scene), (3840, 2160));
    assert_eq!(decode_size(2560, 1440, 1920, 1080, &scene), (2560, 1440));
    assert_eq!(decode_size(1920, 1080, 1920, 1080, &scene), (1920, 1080));
    scene.zoom.enabled = false;
    assert_eq!(decode_size(3840, 2160, 1920, 1080, &scene), (1920, 1080));
    // Custom manual zooms still drive decode resolution even when auto-zoom is off.
    scene.zooms = Some(vec![floe_core::ZoomSegment {
        id: 1,
        start: 0.0,
        end: 2.0,
        scale: 3.0,
        focus: floe_core::ZoomFocus::Fixed {
            point: floe_core::Vec2::CENTER,
        },
        origin: floe_core::ZoomOrigin::Manual,
    }]);
    assert_eq!(decode_size(3840, 2160, 1280, 720, &scene), (3840, 2160));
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
        export: ExportOptions {
            size: crate::Resolution::P720,
            quality: crate::Quality::Standard,
            ..ExportOptions::default()
        },
        ..Settings::default()
    };
    let found = SourceInfo {
        size: (320, 180),
        audio: true,
    };
    assert_eq!(source_info(&take.0).unwrap(), found);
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
        render.contains("fps=60 ")
            && render.contains("-c:v libx264 ")
            && render.contains("-crf 24 ")
            && render.contains("audio=true"),
        "{render}"
    );
}

#[test]
fn an_export_below_the_take_rate_keeps_its_length_with_fewer_frames() {
    let take = TestTake::new("rate");
    let mut meta: Take =
        serde_json::from_slice(&fs::read(take.0.join("take.json")).unwrap()).unwrap();
    meta.fps = 60;
    fs::write(take.0.join("take.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    assert!(
        program("ffmpeg")
            .current_dir(&take.0)
            .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x180:rate=60:duration=1")
            .args(["-c:v", "ffv1", "-threads", "1", "source.mkv"])
            .status()
            .unwrap()
            .success()
    );
    let options = ExportOptions {
        size: crate::Resolution::P720,
        fps: Some(15),
        ..ExportOptions::default()
    };
    let output = render::export_as(&take.0, None, &options, |_| ControlFlow::Continue(())).unwrap();
    let streams = program("ffprobe")
        .args(["-v", "error", "-count_frames", "-show_entries"])
        .args([
            "stream=width,height,nb_read_frames,avg_frame_rate:format=duration",
            "-of",
            "default=noprint_wrappers=1",
        ])
        .arg(&output)
        .output()
        .unwrap();
    let text = String::from_utf8(streams.stdout).unwrap();
    for line in [
        "width=320",
        "height=180",
        "nb_read_frames=15",
        "avg_frame_rate=15/1",
    ] {
        assert!(text.lines().any(|l| l == line), "{line} in {text}");
    }
    let duration: f64 = text
        .lines()
        .find_map(|l| l.strip_prefix("duration="))
        .and_then(|d| d.parse().ok())
        .unwrap();
    assert!((duration - 1.).abs() < 0.1, "{text}");
    let (_, render) = take.logs(output.parent().unwrap(), "export_status=success");
    assert!(render.contains("fps=15 take_fps=60 "), "{render}");
}

fn gif_take() -> (TestTake, ExportOptions) {
    let take = TestTake::new("gif");
    assert!(
        program("ffmpeg")
            .current_dir(&take.0)
            .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=160x90:rate=30:duration=0.6")
            .args(["-c:v", "ffv1", "-threads", "1", "source.mkv"])
            .status()
            .unwrap()
            .success()
    );
    let options = ExportOptions {
        format: ExportFormat::Gif,
        size: crate::Resolution::Native,
        quality: crate::Quality::High,
        fps: Some(15),
    };
    (take, options)
}

#[test]
fn export_gif_writes_valid_gif_and_matches_existing_export() {
    let (take, options) = gif_take();
    let look = Scene::default();
    assert_eq!(existing_export(&take.0, &look, &options).unwrap(), None);
    let mut progress = Vec::new();
    let output = render::export_as(&take.0, None, &options, |p| {
        progress.push((p.frames, p.expected));
        ControlFlow::Continue(())
    })
    .unwrap();
    // Nine frames at 15 fps, composed once for the palette and once for the GIF.
    assert_eq!(progress, (1..=18).map(|n| (n, 18)).collect::<Vec<_>>());
    assert!(!output.parent().unwrap().join("palette.bgra").exists());
    let probe = program("ffprobe")
        .args([
            "-v",
            "error",
            "-count_frames",
            "-show_entries",
            "stream=width,height,nb_read_frames",
            "-of",
            "csv=p=0",
        ])
        .arg(&output)
        .output()
        .unwrap();
    assert!(probe.status.success());
    assert_eq!(String::from_utf8(probe.stdout).unwrap().trim(), "160,90,9");
    assert_eq!(
        output.file_name().and_then(|n| n.to_str()),
        Some("Floe.gif")
    );
    let bytes = fs::read(&output).unwrap();
    assert!(bytes.starts_with(b"GIF89a"), "expected GIF89a header");
    assert_eq!(
        existing_export(&take.0, &look, &options).unwrap(),
        Some(output.clone())
    );
    let (_, render) = take.logs(output.parent().unwrap(), "export_status=success");
    assert!(render.contains("output=Floe.gif codec=gif "), "{render}");
}

#[test]
fn cancelling_either_gif_pass_removes_the_job() {
    let (take, mut options) = gif_take();
    options.quality = crate::Quality::Maximum;
    for stop in [3, 12] {
        let failure = render::export_as(&take.0, None, &options, |p| {
            if p.frames == stop {
                if stop == 12 {
                    let palette = take.jobs()[0].join("palette.bgra");
                    assert_eq!(fs::metadata(palette).unwrap().len(), 16 * 16 * 4);
                }
                ControlFlow::Break(())
            } else {
                ControlFlow::Continue(())
            }
        })
        .unwrap_err();
        assert_eq!(failure.kind(), io::ErrorKind::Interrupted);
        assert!(take.jobs().is_empty());
    }
}

#[test]
fn failed_gif_encoding_keeps_logs_but_not_the_palette() {
    let (take, options) = gif_take();
    render::export_as(&take.0, None, &options, |p| {
        if p.frames == 1 {
            // Block the second pass from opening its output after the palette is ready.
            fs::create_dir(take.jobs()[0].join("render.partial.gif")).unwrap();
        }
        ControlFlow::Continue(())
    })
    .unwrap_err();
    let job = &take.jobs()[0];
    take.logs(job, "export_status=failed");
    for file in ["palette.bgra", "Floe.gif", "export.json"] {
        assert!(!job.join(file).exists());
    }
}

#[test]
fn an_export_leaves_a_record_that_finds_it_again() {
    let take = TestTake::new("record");
    assert!(
        program("ffmpeg")
            .current_dir(&take.0)
            .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=128x72:rate=30:duration=1")
            .args(["-c:v", "ffv1", "-threads", "1", "source.mkv"])
            .status()
            .unwrap()
            .success()
    );
    let options = ExportOptions {
        size: crate::Resolution::P720,
        fps: Some(15),
        ..ExportOptions::default()
    };
    let look = Scene::default();
    assert_eq!(existing_export(&take.0, &look, &options).unwrap(), None);
    let output = render::export_as(&take.0, None, &options, |_| ControlFlow::Continue(())).unwrap();
    let record = fs::read_to_string(output.parent().unwrap().join("export.json")).unwrap();
    assert!(record.contains(r#""fps": 15"#), "{record}");
    assert_eq!(
        existing_export(&take.0, &look, &options).unwrap(),
        Some(output.clone())
    );
    // Options that make the same file for this take find it too: it is smaller than
    // 720p, so Native gives the same size.
    let native = ExportOptions {
        size: crate::Resolution::Native,
        ..options
    };
    assert_eq!(
        existing_export(&take.0, &look, &native).unwrap(),
        Some(output.clone())
    );
    // Another look or frame rate is a new export.
    let padded = Scene {
        padding: 0.05,
        ..Scene::default()
    };
    assert_eq!(existing_export(&take.0, &padded, &options).unwrap(), None);
    let full_rate = ExportOptions {
        fps: None,
        ..options
    };
    assert_eq!(existing_export(&take.0, &look, &full_rate).unwrap(), None);
    // A removed file stands for nothing.
    fs::remove_file(&output).unwrap();
    assert_eq!(existing_export(&take.0, &look, &options).unwrap(), None);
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

#[test]
fn bands_render_the_same_frame_however_rows_are_split() {
    let scene = Scene {
        padding: 0.09,
        corner_radius: 0.05,
        shadow: 0.7,
        background: floe_core::Background::Gradient {
            from: floe_core::dither::Rgba8::rgb(0x4fd1c5),
            to: floe_core::dither::Rgba8::rgb(0x3b5bdb),
            angle: 45.,
        },
        ..Scene::default()
    };
    let (w, h) = (97, 61);
    let source: Vec<u8> = (0..w * h * 4).map(|i| (i * 7 % 253) as u8).collect();
    for layout in [
        FrameLayout::new(w, h, &scene),
        FrameLayout::new(w, h, &Scene::default()),
    ] {
        for cam in [
            Camera::IDENTITY,
            Camera {
                center: Vec2::new(0.37, 0.61),
                scale: 2.3,
            },
        ] {
            let cursor = Some(Vec2::new(0.4, 0.5));
            let mut whole = vec![0; w * h * 4];
            layout.compose_in_bands(&source, cam, cursor, 1.5, &mut whole, h);
            for rows in [1, 2, 7, 16, h - 1, h + 5] {
                let mut split = vec![0; w * h * 4];
                layout.compose_in_bands(&source, cam, cursor, 1.5, &mut split, rows);
                assert!(whole == split, "{rows} rows per band differ");
            }
        }
    }
}

/// `count` raw frames of `len` bytes; frame `i` is filled with `i`.
fn raw_frames(count: u8, len: usize) -> Vec<u8> {
    (0..count).flat_map(|i| vec![i; len]).collect()
}

#[test]
fn every_frame_streams_through_compose_in_order() {
    let input = raw_frames(10, 6);
    let mut output = Vec::new();
    let times = render::stream(&input[..], &mut output, (6, 3), |index, frame, out| {
        assert_eq!(frame, &[index as u8; 6]);
        out.fill(frame[0] * 2);
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(times.frames, 10);
    let expected: Vec<u8> = (0..10u8).flat_map(|i| [i * 2; 3]).collect();
    assert_eq!(output, expected);
}

#[test]
fn an_empty_stream_writes_nothing() {
    let mut output = Vec::new();
    let times = render::stream(&[][..], &mut output, (4, 4), |_, _, _| unreachable!()).unwrap();
    assert_eq!((times.frames, output.len()), (0, 0));
}

#[test]
fn a_cut_off_last_frame_is_an_error() {
    let mut input = raw_frames(4, 8);
    input.truncate(input.len() - 3);
    let e = render::stream(&input[..], std::io::sink(), (8, 8), |_, _, _| {
        ControlFlow::Continue(())
    })
    .unwrap_err();
    assert!(e.to_string().starts_with("Incomplete raw frame"), "{e}");
}

/// An encoder that accepts `left` writes, then fails.
struct Failing {
    left: usize,
}
impl std::io::Write for Failing {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Err(std::io::Error::other("encoder gone"));
        }
        self.left -= 1;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_failing_encoder_stops_the_stream_without_hanging() {
    // Far more frames than fit in flight, so every side must notice and stop.
    let input = raw_frames(200, 16);
    let e = render::stream(&input[..], Failing { left: 5 }, (16, 16), |_, _, _| {
        ControlFlow::Continue(())
    })
    .unwrap_err();
    assert!(e.to_string().contains("encoder gone"), "{e}");
}

/// A decoder that yields `left` bytes of frames, then fails.
struct Broken {
    left: usize,
}
impl std::io::Read for Broken {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.left == 0 {
            return Err(std::io::Error::other("decoder gone"));
        }
        let n = buf.len().min(self.left);
        buf[..n].fill(1);
        self.left -= n;
        Ok(n)
    }
}

#[test]
fn a_failing_decoder_stops_the_stream_with_its_error() {
    let mut output = Vec::new();
    let e = render::stream(Broken { left: 16 * 3 }, &mut output, (16, 16), |_, _, _| {
        ControlFlow::Continue(())
    })
    .unwrap_err();
    assert!(e.to_string().contains("decoder gone"), "{e}");
    assert_eq!(output.len(), 16 * 3);
}

#[test]
fn progress_reads_as_a_share_and_a_time_left() {
    use std::time::Duration;
    let at = |frames| ExportProgress {
        frames,
        expected: 400,
    };
    assert_eq!(at(100).fraction(), 0.25);
    assert_eq!(
        (at(100).percent(), at(399).percent(), at(400).percent()),
        (25, 99, 100)
    );
    assert_eq!(at(401).fraction(), 1.);
    assert_eq!(
        ExportProgress {
            frames: 3,
            expected: 0
        }
        .fraction(),
        0.
    );
    assert_eq!(at(4).remaining(Duration::from_secs(1)), None);
    assert_eq!(at(100).remaining(Duration::from_millis(100)), None);
    assert_eq!(
        at(100).remaining(Duration::from_secs(5)),
        Some(Duration::from_secs(15))
    );
    assert_eq!(
        at(400).remaining(Duration::from_secs(9)),
        Some(Duration::ZERO)
    );
}

/// An encoder that takes `delay` to accept each frame.
struct Slow<W> {
    inner: W,
    delay: std::time::Duration,
}
impl<W: std::io::Write> std::io::Write for Slow<W> {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        std::thread::sleep(self.delay);
        self.inner.write_all(buf)?;
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        self.inner.flush()
    }
}
impl<R: std::io::Read> std::io::Read for Slow<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        std::thread::sleep(self.delay);
        self.inner.read(buf)
    }
}

#[test]
fn a_slow_encoder_shows_as_compose_waiting_on_the_encoder() {
    use std::time::Duration;
    let input = raw_frames(12, 64);
    let slow = Slow {
        inner: std::io::sink(),
        delay: Duration::from_millis(15),
    };
    let times = render::stream(&input[..], slow, (64, 64), |_, _, _| {
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(times.frames, 12);
    assert!(times.wait_encode > times.wait_decode * 2, "{times}");
    assert!(times.write >= Duration::from_millis(15 * 12), "{times}");
}

#[test]
fn a_slow_decoder_shows_as_compose_waiting_on_the_decoder() {
    use std::time::Duration;
    let input = raw_frames(12, 64);
    // Each frame arrives in one read of 1 byte and one of the rest, so two delays.
    let slow = Slow {
        inner: &input[..],
        delay: Duration::from_millis(10),
    };
    let times = render::stream(slow, std::io::sink(), (64, 64), |_, _, _| {
        ControlFlow::Continue(())
    })
    .unwrap();
    assert_eq!(times.frames, 12);
    assert!(times.wait_decode > times.wait_encode * 2, "{times}");
    assert!(times.read >= Duration::from_millis(20 * 12), "{times}");
}

#[test]
fn stream_times_read_as_log_fields() {
    use std::time::Duration;
    let times = render::StreamTimes {
        frames: 3,
        wait_decode: Duration::from_millis(1200),
        wait_encode: Duration::from_millis(30),
        read: Duration::from_millis(900),
        write: Duration::from_millis(5),
    };
    assert_eq!(
        times.to_string(),
        "wait_decode_ms=1200 wait_encode_ms=30 read_ms=900 write_ms=5"
    );
}

#[test]
fn compose_breaking_cancels_the_stream() {
    let input = raw_frames(50, 8);
    let mut output = Vec::new();
    let e = render::stream(&input[..], &mut output, (8, 8), |index, _, _| {
        if index == 4 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::Interrupted);
    // Only frames composed before the cancel reach the encoder.
    assert_eq!(output.len(), 4 * 8);
}

/// A short take with a real source, for exports that need ffmpeg.
fn ffv1_take(name: &str) -> TestTake {
    let take = TestTake::new(name);
    assert!(
        program("ffmpeg")
            .current_dir(&take.0)
            .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x180:rate=30:duration=0.9")
            .args(["-c:v", "ffv1", "-threads", "1", "source.mkv"])
            .status()
            .unwrap()
            .success()
    );
    take
}

#[test]
fn playback_reports_a_later_segment_it_cannot_read() {
    let take = ffv1_take("play-lost");
    let scene = Scene {
        cuts: vec![floe_core::CutRange {
            start: 0.4,
            end: 0.7,
        }],
        ..Scene::default()
    };
    // The file goes bad with the last frame before the cut, so the first segment plays
    // to its end and the second has nothing to decode.
    let source = take.0.join("source.mkv");
    let playback = Playback::start(&take.0, &scene, 0., (64, 36), move |frame| {
        if frame.time > 0.35 {
            fs::write(&source, "gone")?;
        }
        Ok(frame.time)
    });
    let mut shown = 0;
    let failure = loop {
        match playback.next() {
            Next::Frame(_) => shown += 1,
            Next::Pending => std::thread::sleep(std::time::Duration::from_millis(5)),
            Next::Ended => panic!("playback ended as if the take were over"),
            Next::Failed(e) => break e,
        }
    };
    assert_eq!(shown, 12);
    assert_eq!(
        failure.to_string(),
        "Could not play the take; the source is unchanged."
    );
}

#[test]
fn cancelling_after_the_last_frame_does_not_publish() {
    let take = ffv1_take("late-cancel");
    let mut calls = 0;
    let error = crate::export_as_with_publish(
        &take.0,
        None,
        &ExportOptions::default(),
        |p| {
            calls += 1;
            assert_eq!(p.frames, calls);
            ControlFlow::Continue(())
        },
        || {
            let jobs = take.jobs();
            assert_eq!(jobs.len(), 1);
            let job = &jobs[0];
            assert!(job.join("export.json").is_file());
            assert!(job.join("render.partial.mp4").is_file());
            assert!(!job.join("Floe.mp4").exists());
            ControlFlow::Break(())
        },
    )
    .unwrap_err();
    assert_eq!(calls, 27);
    assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
    assert!(take.jobs().is_empty());
}

#[test]
fn a_cancelled_export_stops_and_leaves_nothing_behind() {
    let take = ffv1_take("cancel");
    assert!(!source_info(&take.0).unwrap().audio);
    let mut calls = 0;
    let e = render::export_with(&take.0, None, &Settings::default(), |p| {
        calls += 1;
        if p.frames == 3 {
            ControlFlow::Break(())
        } else {
            ControlFlow::Continue(())
        }
    })
    .unwrap_err();
    assert_eq!(e.kind(), std::io::ErrorKind::Interrupted);
    assert_eq!(calls, 3);
    let renders = fs::read_dir(take.0.join("renders")).map_or(0, |d| d.count());
    assert_eq!(renders, 0, "a cancelled export left a job directory");
}

#[test]
fn interior_cuts_remove_fragments_in_mp4_with_audio_and_gif() {
    let take = TestTake::new("interior-cuts");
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
                "testsrc2=size=320x180:rate=30:duration=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:sample_rate=48000:duration=2",
                "-c:v",
                "ffv1",
                "-c:a",
                "pcm_s16le",
                "-threads",
                "1",
                "source.mkv",
            ])
            .status()
            .unwrap()
            .success()
    );
    let scene = Scene {
        cuts: vec![floe_core::CutRange {
            start: 0.5,
            end: 1.3,
        }],
        ..Scene::default()
    };
    // 2.0s minus 0.8s removed fragment = 1.2s expected output.
    let mp4 = render::export_as(
        &take.0,
        Some(scene.clone()),
        &ExportOptions {
            format: ExportFormat::Mp4,
            size: crate::Resolution::Native,
            quality: crate::Quality::Standard,
            fps: Some(30),
        },
        |_| ControlFlow::Continue(()),
    )
    .expect("MP4 export with interior cut should succeed");
    let probed_mp4 = probe(&mp4).expect("probing cut MP4");
    assert!(probed_mp4.audio, "cut MP4 should keep synced audio");
    assert!(
        (probed_mp4.duration - 1.2).abs() < 0.15,
        "expected ~1.2s cut MP4, got {:.3}s",
        probed_mp4.duration
    );

    let gif = render::export_as(
        &take.0,
        Some(scene),
        &ExportOptions {
            format: ExportFormat::Gif,
            size: crate::Resolution::Native,
            quality: crate::Quality::Standard,
            fps: Some(15),
        },
        |_| ControlFlow::Continue(()),
    )
    .expect("GIF export with interior cut should succeed");
    let head = fs::read(&gif).unwrap();
    assert!(head.starts_with(b"GIF89a"));
}

#[test]
fn cut_filtergraphs_normalize_pts_before_trimming() {
    let segs = [(0.0, 1.0), (2.0, 3.5)];
    let vf = render::video_cut_filter(&segs, 30, 640, 360);
    assert!(vf.starts_with("[0:v:0]setpts=PTS-STARTPTS,split=2"));
    let af = render::audio_cut_filter(&segs, 0.25);
    assert!(af.starts_with("[1:a:0]asetpts=PTS-0.250000/TB,"), "{af}");
}

#[test]
fn the_first_frame_after_a_cut_shows_the_pointer_where_that_frame_had_it() {
    let take = TestTake::new("cut-pointer");
    // The pointer rests in the first corner, and crosses to the last inside the cut.
    let mut pointer = floe_core::CursorTrack::new();
    for i in 0..=27 {
        let at = if i < 8 { 0.1 } else { 0.9 };
        pointer.push_sample(f64::from(i) / 30., floe_core::Vec2::new(at, at));
    }
    let meta = Take {
        version: 1,
        scene: Scene {
            cuts: vec![floe_core::CutRange {
                start: 0.2,
                end: 0.6,
            }],
            zooms: Some(Vec::new()),
            padding: 0.,
            corner_radius: 0.,
            shadow: 0.,
            ..Scene::default()
        },
        pointer,
        duration: 0.9,
        fps: 30,
    };
    fs::write(take.0.join("take.json"), serde_json::to_vec(&meta).unwrap()).unwrap();
    assert!(
        program("ffmpeg")
            .current_dir(&take.0)
            .args(["-v", "error", "-nostdin", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x180:rate=30:duration=0.9,drawbox=color=gray:t=fill")
            .args(["-c:v", "ffv1", "-threads", "1", "source.mkv"])
            .status()
            .unwrap()
            .success()
    );
    for (format, rate, before, after) in
        [(ExportFormat::Mp4, 30, 5, 6), (ExportFormat::Gif, 15, 2, 3)]
    {
        let options = ExportOptions {
            format,
            size: crate::Resolution::Native,
            quality: crate::Quality::High,
            fps: Some(rate),
        };
        let output =
            render::export_as(&take.0, None, &options, |_| ControlFlow::Continue(())).unwrap();
        let frames = program("ffmpeg")
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(&output)
            .args(["-pix_fmt", "gray", "-f", "rawvideo", "pipe:1"])
            .output()
            .unwrap()
            .stdout;
        // How far each corner strays from the plain gray around it.
        let corners = |frame: usize| {
            let frame = &frames[frame * 320 * 180..][..320 * 180];
            let plain = frame[90 * 320 + 160];
            let stray = |x0: usize, y0: usize| {
                (y0..y0 + 60)
                    .flat_map(|y| (x0..x0 + 100).map(move |x| y * 320 + x))
                    .map(|i| u32::from(frame[i].abs_diff(plain)))
                    .max()
                    .unwrap()
            };
            (stray(0, 0) > 40, stray(220, 120) > 40)
        };
        assert_eq!(corners(before), (true, false), "{format:?} before the cut");
        assert_eq!(corners(after), (false, true), "{format:?} after the cut");
    }
}

/// A short take, black but for one white frame, with a short tone that starts
/// together with that frame. Each track starts where the test says on the file's clock.
fn flash_and_beep_take(name: &str, video_start: f64, audio_start: f64, flash: u32) -> TestTake {
    let take = TestTake::new(name);
    let video = format!(
        "testsrc2=size=64x36:rate=30:duration=0.8,\
         geq=lum='if(eq(N,{flash}),235,16)':cb=128:cr=128"
    );
    let beep = video_start + f64::from(flash) / 30. - audio_start;
    let audio =
        format!("aevalsrc='0.8*sin(2*PI*1000*t)*between(t,{beep},{beep}+0.04)':s=48000:d=0.85");
    assert!(
        program("ffmpeg")
            .current_dir(&take.0)
            .args(["-v", "error", "-nostdin"])
            .args(["-itsoffset", &video_start.to_string()])
            .args(["-f", "lavfi", "-i", &video])
            .args(["-itsoffset", &audio_start.to_string()])
            .args(["-f", "lavfi", "-i", &audio])
            .args(["-map", "0:v", "-map", "1:a"])
            .args(["-c:v", "ffv1", "-c:a", "pcm_s16le", "source.mkv"])
            .status()
            .unwrap()
            .success()
    );
    take
}

/// When the white frame shows and when the tone starts in an exported MP4, in seconds.
fn flash_and_beep(mp4: &Path) -> (f64, f64) {
    let decode = |args: &str| {
        let out = program("ffmpeg")
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(mp4)
            .args(args.split(' '))
            .arg("pipe:1")
            .output()
            .unwrap();
        assert!(out.status.success());
        out.stdout
    };
    let luma = decode("-map 0:v:0 -vf scale=1:1 -pix_fmt gray -f rawvideo");
    // Silence stands in for a gap before the first packet, so a sample's index is its time.
    let tone = decode("-map 0:a:0 -af aresample=async=1:first_pts=0 -ac 1 -ar 48000 -f s16le");
    let flash = luma.iter().position(|&y| y > 128).expect("a white frame");
    let beep = tone
        .as_chunks::<2>()
        .0
        .iter()
        .position(|&s| i16::from_le_bytes(s).unsigned_abs() > 3000)
        .expect("a tone");
    (flash as f64 / 30., beep as f64 / 48_000.)
}

#[test]
fn audio_stays_on_the_video_clock_whichever_track_starts_first() {
    let cut = Scene {
        cuts: vec![floe_core::CutRange {
            start: 0.2,
            end: 0.6,
        }],
        ..Scene::default()
    };
    let trim = Scene {
        trim: Some(floe_core::Trim {
            start: 0.1,
            end: 0.75,
        }),
        ..Scene::default()
    };
    // Same start as the control, then the microphone late, then the screen late.
    for (case, video, audio) in [("same", 0., 0.), ("mic", 0., 0.1), ("screen", 0.1, 0.)] {
        let removed = flash_and_beep_take(&format!("removed-{case}"), video, audio, 12);
        let mp4 = render::export(&removed.0, Some(cut.clone()), &Settings::default()).unwrap();
        let samples = program("ffmpeg")
            .args(["-v", "error", "-nostdin", "-i"])
            .arg(mp4)
            .args(["-map", "0:a:0", "-f", "s16le", "pipe:1"])
            .output()
            .unwrap();
        assert!(samples.status.success() && !samples.stdout.is_empty());
        assert!(
            samples
                .stdout
                .as_chunks::<2>()
                .0
                .iter()
                .all(|&s| i16::from_le_bytes(s).unsigned_abs() < 3000)
        );
        // The flash inside the first segment, and after the cut.
        for (flash, after_cut) in [(4, 4. / 30.), (20, 8. / 30.)] {
            let take = flash_and_beep_take(&format!("av-{case}-{flash}"), video, audio, flash);
            let at = f64::from(flash) / 30.;
            for (scene, expected) in [
                (Scene::default(), at),
                (trim.clone(), at - 0.1),
                (cut.clone(), after_cut),
            ] {
                let mp4 =
                    render::export(&take.0, Some(scene.clone()), &Settings::default()).unwrap();
                let (seen, heard) = flash_and_beep(&mp4);
                let context = format!("{case} {flash} trim={:?} cuts={:?}", scene.trim, scene.cuts);
                assert!((seen - expected).abs() < 0.001, "{context}: seen {seen}");
                assert!((heard - expected).abs() < 0.03, "{context}: heard {heard}");
            }
        }
    }
}

#[test]
fn the_studio_seeks_on_the_video_clock_of_a_take_whose_microphone_starts_first() {
    let take = flash_and_beep_take("av-studio", 0.1, 0., 15);
    let white = |frame: &PreviewFrame| frame.rgba[0] > 128;
    let still = |at| preview(&take.0, &Scene::default(), at, (64, 36)).unwrap();
    assert!(white(&still(0.5)));
    assert!(!white(&still(0.5 - 1. / 30.)) && !white(&still(0.5 + 1. / 30.)));
    let playback = Playback::start(&take.0, &Scene::default(), 0.4, (64, 36), Ok);
    let shown = loop {
        match playback.next() {
            Next::Frame(frame) if white(&frame) => break frame.time,
            Next::Frame(_) => {}
            Next::Pending => std::thread::sleep(std::time::Duration::from_millis(5)),
            Next::Ended => panic!("no white frame"),
            Next::Failed(e) => panic!("{e}"),
        }
    };
    assert!((shown - 0.5).abs() < 1e-6, "shown at {shown}");
}
