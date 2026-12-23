//! Live-only options. In particular, never apply small probe limits to existing takes.
use crate::settings::{Quality, Resolution, Settings};
use crate::{capabilities::Encoder, err, tools::program};
use std::{ffi::OsString, io, process::Command};

pub(super) enum Input {
    Gdi,
    AvFoundation(usize),
    X11(OsString),
}

impl Input {
    pub(super) fn current(index: usize) -> io::Result<Self> {
        Ok(if cfg!(windows) {
            Self::Gdi
        } else if cfg!(target_os = "macos") {
            Self::AvFoundation(index)
        } else {
            Self::X11(std::env::var_os("DISPLAY").ok_or_else(|| err("No X11 display"))?)
        })
    }
}

/// Microphone input. Each desktop device has its own audio companion.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Microphone {
    /// DirectShow device name (Windows has no "default" alias).
    DirectShow(String),
    /// The AVFoundation default audio device, opened with the screen.
    AvFoundation,
    /// The ALSA `default` PCM, which PipeWire and PulseAudio route to the default source.
    Alsa,
}

impl Microphone {
    /// The system microphone for `input`, or a message explaining why there is none.
    pub(super) fn find(input: &Input) -> io::Result<Self> {
        match input {
            Input::Gdi => {
                let out = program("ffmpeg")
                    .args(["-hide_banner", "-list_devices", "true", "-f", "dshow"])
                    .args(["-i", "dummy"])
                    .output()
                    .map_err(|e| err(format!("Could not list microphones ({e})")))?;
                first_dshow_audio(&String::from_utf8_lossy(&out.stderr))
                    .map(Self::DirectShow)
                    .ok_or_else(|| {
                        err("No microphone found. Connect one or turn off the microphone in Settings.")
                    })
            }
            Input::AvFoundation(_) => Ok(Self::AvFoundation),
            Input::X11(_) => Ok(Self::Alsa),
        }
    }
}

/// First audio device in `ffmpeg -list_devices true -f dshow -i dummy` output, as the
/// name to open it by. FFmpeg 5+ prints `"Name" (audio)`; older builds print names under
/// a "DirectShow audio devices" heading. Both print an `Alternative name` line after it.
///
/// The dshow input is `audio=NAME`, and FFmpeg splits it at `:` to open a second device
/// (`video=NAME:audio=NAME`), so a name with a colon in it cannot be opened. Such a
/// device is opened by its alternative name, which is unique and has none; one listed
/// without an alternative name is skipped.
pub(super) fn first_dshow_audio(listing: &str) -> Option<String> {
    let quoted = |line: &str| {
        let start = line.find('"')? + 1;
        let len = line[start..].find('"')?;
        Some(line[start..start + len].to_owned()).filter(|n| !n.is_empty())
    };
    let mut in_audio_section = false;
    // An audio device found with a colon in its name, waiting for its alternative name.
    let mut needs_alternative = false;
    for line in listing.lines() {
        if line.contains("Alternative name") {
            if std::mem::take(&mut needs_alternative)
                && let Some(name) = quoted(line).filter(|n| !n.contains(':'))
            {
                return Some(name);
            }
            continue;
        }
        needs_alternative = false;
        if line.contains("DirectShow audio devices") {
            in_audio_section = true;
        } else if line.contains("DirectShow video devices") {
            in_audio_section = false;
        } else if (line.trim_end().ends_with("(audio)") || in_audio_section)
            && let Some(name) = quoted(line)
        {
            if !name.contains(':') {
                return Some(name);
            }
            needs_alternative = true;
        }
    }
    None
}

/// Everything the user can change about a capture.
pub(super) struct Options {
    pub encoder: Encoder,
    pub cpu_only: bool,
    pub threads: usize,
    pub monitor: Option<crate::Monitor>,
    pub use_ddagrab: bool,
    pub embed_cursor: bool,
    pub fps: u32,
    pub resolution: Resolution,
    pub quality: Quality,
    pub microphone: Option<Microphone>,
}

impl Options {
    /// `FLOE_CAPTURE_NATIVE=1` still forces the full desktop size, as in 0.3.
    pub(super) fn from_settings(settings: &Settings, native: bool) -> Self {
        Self {
            encoder: Encoder::Cpu,
            cpu_only: settings.cpu_encoder,
            threads: std::thread::available_parallelism().map_or(1, usize::from),
            monitor: None,
            use_ddagrab: false,
            embed_cursor: false,
            fps: settings.fps,
            resolution: if native {
                Resolution::Native
            } else {
                settings.resolution
            },
            quality: settings.quality,
            microphone: None,
        }
    }
}

// Pad odd edges first; neither path ever crops. Fit the entire virtual desktop in
// the box, including portrait/ultrawide layouts. Normalized pointer coordinates
// continue to refer to the whole frame, not just the top-left monitor.
const PAD: &str = "pad=ceil(iw/2)*2:ceil(ih/2)*2";

pub(super) fn video_filter(resolution: Resolution) -> String {
    match resolution.bounds() {
        None => PAD.to_owned(),
        Some((w, h)) => format!(
            "{PAD},scale=w='min(iw,{w})':h='min(ih,{h})':force_original_aspect_ratio=decrease:force_divisible_by=2:flags=bilinear,setsar=1"
        ),
    }
}

pub(super) fn command(input: &Input, options: &Options) -> Command {
    let mut cmd = program("ffmpeg");
    cmd.args(arguments(input, options));
    cmd
}

/// No device, process, environment or filesystem access.
pub(super) fn arguments(input: &Input, options: &Options) -> Vec<OsString> {
    // Command stores opaque OS arguments without quoting or parsing them.
    let mut cmd = Command::new("ffmpeg");
    let fps = options.fps.to_string();
    let dda = options
        .monitor
        .as_ref()
        .and_then(|m| m.duplication)
        .filter(|_| options.use_ddagrab && matches!(input, Input::Gdi));
    cmd.args([
        "-hide_banner",
        "-loglevel",
        if matches!(input, Input::Gdi) {
            "warning"
        } else {
            "error"
        },
        "-n",
        "-nostats",
        "-stats_period",
        "0.05",
        "-progress",
        "pipe:1",
        "-filter_threads",
        "2",
    ]);
    if dda.is_none() && !matches!(input, Input::AvFoundation(_)) {
        // Known fixed-rate desktop device: keep the first packet (GDI needs its
        // BMP header), but don't buffer a stream's worth of frames to guess FPS.
        cmd.args([
            "-probesize",
            "32",
            "-analyzeduration",
            "1",
            "-fpsprobesize",
            "0",
            "-threads",
            "1",
        ]);
    }
    match input {
        Input::Gdi if let Some((adapter, _)) = dda => cmd.args([
            "-init_hw_device",
            &format!("d3d11va=floe:{adapter}"),
            "-filter_hw_device",
            "floe",
        ]),
        Input::Gdi => {
            cmd.args(["-f", "gdigrab", "-framerate", &fps, "-draw_mouse", "0"]);
            if let Some(m) = &options.monitor {
                cmd.args([
                    "-offset_x",
                    &m.left.to_string(),
                    "-offset_y",
                    &m.top.to_string(),
                    "-video_size",
                    &format!("{}x{}", m.width, m.height),
                ]);
            }
            cmd.args(["-i", "desktop"])
        }
        Input::X11(display) => {
            cmd.args([
                "-f",
                "x11grab",
                "-framerate",
                &fps,
                "-draw_mouse",
                if options.embed_cursor { "1" } else { "0" },
            ]);
            if let Some(m) = &options.monitor {
                cmd.args([
                    "-grab_x",
                    &m.left.to_string(),
                    "-grab_y",
                    &m.top.to_string(),
                    "-video_size",
                    &format!("{}x{}", m.width, m.height),
                ]);
            }
            cmd.arg("-i").arg(display)
        }
        Input::AvFoundation(index) => {
            let audio = if matches!(options.microphone, Some(Microphone::AvFoundation)) {
                "default"
            } else {
                "none"
            };
            cmd.args([
                "-f",
                "avfoundation",
                "-capture_cursor",
                if options.embed_cursor { "1" } else { "0" },
                "-capture_mouse_clicks",
                "0",
                "-framerate",
                &fps,
                "-i",
            ])
            .arg(format!("Capture screen {index}:{audio}"))
        }
    };
    // FFmpeg reads every input on its own thread. The bundled FFmpeg 9.1 treats
    // `-thread_queue_size` as output-only and refuses to open an input after it.
    match &options.microphone {
        Some(Microphone::DirectShow(name)) => {
            cmd.args(["-f", "dshow", "-i"]).arg(format!("audio={name}"));
        }
        Some(Microphone::Alsa) => {
            cmd.args(["-f", "alsa", "-i", "default"]);
        }
        Some(Microphone::AvFoundation) | None => (),
    }
    if options.microphone.is_some() {
        cmd.args(["-c:a", "aac", "-b:a", "160k"]);
    } else {
        cmd.arg("-an");
    }
    if let Some((_, output)) = dda {
        cmd.args(["-filter_complex", &format!("ddagrab=output_idx={output}:framerate={fps}:draw_mouse=0,hwdownload,format=bgra,{}[video]", video_filter(options.resolution)), "-map", "[video]"]);
        if options.microphone.is_some() {
            cmd.args(["-map", "0:a:0"]);
        }
    } else {
        cmd.arg("-vf").arg(video_filter(options.resolution));
    }
    if matches!(input, Input::Gdi) {
        cmd.args(["-fps_mode:v", "vfr"]);
    }
    if options.encoder != Encoder::Cpu {
        options.encoder.hardware_args(&mut cmd, options.quality);
    } else {
        cmd.args(["-c:v", "libx264", "-preset", "ultrafast"]);
        let threads = if matches!(input, Input::Gdi) {
            options.threads.to_string()
        } else {
            cmd.args(["-tune", "zerolatency"]);
            "2".into()
        };
        cmd.args([
            "-crf",
            &options.quality.capture_crf().to_string(),
            "-pix_fmt",
            "yuv420p",
            "-threads",
            &threads,
        ]);
    }
    cmd.get_args().map(OsString::from).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(cmd: &Command) -> Vec<String> {
        cmd.get_args()
            .map(|s| s.to_str().unwrap().to_owned())
            .collect()
    }
    fn has(args: &[String], pair: [&str; 2]) -> bool {
        args.windows(2).any(|a| a[0] == pair[0] && a[1] == pair[1])
    }
    fn options(resolution: Resolution) -> Options {
        Options {
            encoder: Encoder::Cpu,
            cpu_only: false,
            threads: 16,
            monitor: None,
            use_ddagrab: false,
            embed_cursor: false,
            fps: 30,
            resolution,
            quality: Quality::High,
            microphone: None,
        }
    }

    #[test]
    fn resize_only_after_opening_the_full_device() {
        for (input, device, cursor) in [
            (Input::Gdi, "desktop", "0"),
            (Input::X11(":97".into()), ":97", "0"),
        ] {
            for resolution in Resolution::ALL {
                let args = args(&command(&input, &options(resolution)));
                let index = args.iter().position(|s| s == "-i").unwrap();
                let (before, after) = args.split_at(index);
                assert_eq!(after[1], device);
                assert!(has(before, ["-draw_mouse", cursor]));
                assert!(has(before, ["-fpsprobesize", "0"]));
                assert!(!before.iter().any(|s| {
                    ["-video_size", "-offset_x", "-offset_y", "-vf"].contains(&s.as_str())
                }));
                assert!(has(after, ["-vf", &video_filter(resolution)]));
                assert!(after.contains(&"-an".to_owned()));
            }
        }
    }

    #[test]
    fn one_cursor_and_the_selected_display_with_or_without_a_microphone() {
        let mut o = options(Resolution::P720);
        o.monitor = Some(crate::Monitor {
            left: 1920,
            top: 30,
            width: 1280,
            height: 960,
            ..side_monitor()
        });
        for embed in [true, false] {
            o.embed_cursor = embed;
            let flag = if embed { "1" } else { "0" };
            let x = args(&command(&Input::X11(":11.1".into()), &o));
            for pair in [
                ["-grab_x", "1920"],
                ["-grab_y", "30"],
                ["-video_size", "1280x960"],
                ["-draw_mouse", flag],
                ["-i", ":11.1"],
            ] {
                assert!(has(&x, pair));
            }
            for mic in [true, false] {
                o.microphone = mic.then_some(Microphone::AvFoundation);
                let mac = args(&command(&Input::AvFoundation(2), &o));
                assert!(has(&mac, ["-capture_cursor", flag]));
                assert!(has(&mac, ["-capture_mouse_clicks", "0"]));
                assert!(has(
                    &mac,
                    [
                        "-i",
                        if mic {
                            "Capture screen 2:default"
                        } else {
                            "Capture screen 2:none"
                        }
                    ]
                ));
            }
        }
    }

    fn side_monitor() -> crate::Monitor {
        crate::Monitor {
            name: "Left".into(),
            left: -1920,
            top: -50,
            width: 1920,
            height: 1080,
            duplication: Some((1, 2)),
        }
    }
    #[test]
    fn selected_screen_and_audio_are_scoped_to_the_correct_input() {
        for fps in [30, 60] {
            for mic in [false, true] {
                for duplicate in [false, true] {
                    let mut o = options(Resolution::P1080);
                    o.monitor = Some(side_monitor());
                    o.use_ddagrab = duplicate;
                    o.fps = fps;
                    o.microphone = mic.then(|| Microphone::DirectShow("Desk mic".into()));
                    let a = args_of(&o);
                    assert!(!a.iter().any(|v| v == "-thread_queue_size"));
                    assert_eq!(has(&a, ["-f", "dshow"]), mic);
                    assert_eq!(has(&a, ["-c:a", "aac"]), mic);
                    assert!(has(&a, ["-fps_mode:v", "vfr"]));
                    if duplicate {
                        assert!(has(&a, ["-init_hw_device", "d3d11va=floe:1"]));
                        assert!(a.iter().any(|s|s.contains(&format!("ddagrab=output_idx=2:framerate={fps}:draw_mouse=0,hwdownload,format=bgra"))));
                        assert_eq!(has(&a, ["-map", "0:a:0"]), mic);
                    } else {
                        assert!(has(&a, ["-offset_x", "-1920"]) && has(&a, ["-offset_y", "-50"]));
                        assert!(
                            has(&a, ["-video_size", "1920x1080"])
                                && has(&a, ["-framerate", &fps.to_string()])
                        );
                    }
                }
            }
        }
    }
    #[test]
    fn encoder_and_quality_do_not_change_microphone_input_scoping() {
        for encoder in [Encoder::Cpu, Encoder::Amf, Encoder::Nvenc, Encoder::Qsv] {
            for fps in [30, 60] {
                for quality in Quality::ALL {
                    for mic in [false, true] {
                        for duplicate in [false, true] {
                            let mut o = options(Resolution::P1080);
                            o.monitor = Some(side_monitor());
                            o.use_ddagrab = duplicate;
                            o.encoder = encoder;
                            o.fps = fps;
                            o.quality = quality;
                            o.microphone = mic.then(|| Microphone::DirectShow("Test mic".into()));
                            let a = args_of(&o);
                            assert!(has(&a, ["-c:v", encoder.name()]));
                            assert_eq!(has(&a, ["-f", "dshow"]), mic);
                            assert!(!a.iter().any(|s| s == "-thread_queue_size"));
                            let key = match encoder {
                                Encoder::Cpu => "-crf",
                                Encoder::Amf => "-qp_p",
                                Encoder::Nvenc => "-qp",
                                Encoder::Qsv => "-global_quality",
                                Encoder::VideoToolbox => unreachable!("Windows encoder set"),
                            };
                            assert!(has(&a, [key, &quality.capture_crf().to_string()]));
                            if mic {
                                let pos = a.iter().position(|s| s == "audio=Test mic").unwrap();
                                assert!(!a[..pos].iter().any(|s| s == "-fps_mode:v"
                                    || s == "-c:v"
                                    || s == "-c:a"
                                    || s == "-map"));
                            }
                        }
                    }
                }
            }
        }
    }
    #[test]
    fn cpu_file_encoder_uses_available_threads_on_windows_only() {
        let o = options(Resolution::P1080);
        let a = args_of(&o);
        assert!(has(&a, ["-threads", "16"]));
        assert!(!a.iter().any(|s| s == "zerolatency"));
        let linux = args(&command(&Input::X11(":0".into()), &o));
        assert!(has(&linux, ["-tune", "zerolatency"]) && has(&linux, ["-threads", "2"]));
    }
    #[test]
    fn settings_reach_the_encoder() {
        let settings = Settings {
            resolution: Resolution::P1440,
            fps: 60,
            quality: Quality::Maximum,
            ..Settings::default()
        };
        let args = args(&command(
            &Input::X11(":0".into()),
            &Options::from_settings(&settings, false),
        ));
        assert!(has(&args, ["-framerate", "60"]));
        assert!(has(&args, ["-crf", "12"]));
        assert!(
            args.iter()
                .any(|a| a.contains("min(iw,2560)") && a.contains("min(ih,1440)"))
        );
        // The environment override keeps the full desktop size.
        let native = args_of(&Options::from_settings(&settings, true));
        assert!(has(&native, ["-vf", PAD]));
    }

    fn args_of(options: &Options) -> Vec<String> {
        args(&command(&Input::Gdi, options))
    }

    #[test]
    fn microphone_adds_an_audio_input_per_platform() {
        let mut o = options(Resolution::P1080);
        o.microphone = Some(Microphone::DirectShow("Mic (USB)".into()));
        let win = args_of(&o);
        assert!(has(&win, ["-f", "dshow"]) && has(&win, ["-i", "audio=Mic (USB)"]));
        assert!(has(&win, ["-c:a", "aac"]) && !win.contains(&"-an".to_owned()));
        // The video device stays the first input, so pointer timing is unchanged.
        let first = win.iter().position(|a| a == "-i").unwrap();
        assert_eq!(win[first + 1], "desktop");

        o.microphone = Some(Microphone::Alsa);
        let linux = args(&command(&Input::X11(":0".into()), &o));
        assert!(has(&linux, ["-f", "alsa"]) && has(&linux, ["-i", "default"]));
        // FFmpeg 9 rejects this input option outright.
        for args in [&win, &linux] {
            assert!(!args.contains(&"-thread_queue_size".to_owned()));
        }

        o.microphone = Some(Microphone::AvFoundation);
        let mac = args(&command(&Input::AvFoundation(0), &o));
        assert!(has(&mac, ["-i", "Capture screen 0:default"]));
        assert_eq!(mac.iter().filter(|a| *a == "-i").count(), 1);
        o.microphone = None;
        let silent = args(&command(&Input::AvFoundation(0), &o));
        assert!(
            has(&silent, ["-i", "Capture screen 0:none"]) && silent.contains(&"-an".to_owned())
        );
    }

    #[test]
    fn finds_the_first_directshow_microphone() {
        let modern = r#"[dshow @ 0000020] "Integrated Camera" (video)
[dshow @ 0000020]   Alternative name "@device_pnp_\\?\usb#vid"
[dshow @ 0000020] "Microphone Array (Realtek(R) Audio)" (audio)
[dshow @ 0000020]   Alternative name "@device_cm_{33D9A762}\wave_{1}"
[dshow @ 0000020] "Headset (USB)" (audio)
dummy: Immediate exit requested"#;
        assert_eq!(
            first_dshow_audio(modern).as_deref(),
            Some("Microphone Array (Realtek(R) Audio)")
        );
        let legacy = r#"[dshow @ 01] DirectShow video devices
[dshow @ 01]  "Integrated Camera"
[dshow @ 01] DirectShow audio devices
[dshow @ 01]  "Microphone (USB)"
[dshow @ 01]     Alternative name "@device_cm_{1}""#;
        assert_eq!(
            first_dshow_audio(legacy).as_deref(),
            Some("Microphone (USB)")
        );
        let none = r#"[dshow @ 01] "Integrated Camera" (video)
[in#0 @ 01] Error opening input: Immediate exit requested"#;
        assert_eq!(first_dshow_audio(none), None);
    }

    #[test]
    fn a_microphone_with_a_colon_is_opened_by_its_alternative_name() {
        let listing = r#"[dshow @ 01] "Mic: Studio (USB)" (audio)
[dshow @ 01]   Alternative name "@device_cm_{33D9A762}\wave_{7}"
[dshow @ 01] "Headset (USB)" (audio)
[dshow @ 01]   Alternative name "@device_cm_{33D9A762}\wave_{8}""#;
        assert_eq!(
            first_dshow_audio(listing).as_deref(),
            Some(r"@device_cm_{33D9A762}\wave_{7}")
        );
        // Listed without an alternative name, it cannot be opened: the next one is.
        let bare = r#"[dshow @ 01] "Mic: Studio" (audio)
[dshow @ 01] "Headset (USB)" (audio)"#;
        assert_eq!(first_dshow_audio(bare).as_deref(), Some("Headset (USB)"));
    }

    #[test]
    fn ffmpeg_fits_the_far_corner_instead_of_selecting_a_capture_region() {
        // Use a packed RGB fixture so odd source dimensions aren't truncated
        // before our filter sees them. No display or personal content involved.
        for (src, resolution, w, h) in [
            ("3840x1080", Resolution::P1080, 1920, 540),
            ("1200x2400", Resolution::P1080, 540, 1080),
            ("321x181", Resolution::P1080, 322, 182),
            ("2560x720", Resolution::Native, 2560, 720),
            ("3840x2160", Resolution::P720, 1280, 720),
        ] {
            let filter = video_filter(resolution);
            let image = program("ffmpeg").args([
                "-nostdin", "-v", "error", "-filter_threads", "2", "-f", "lavfi", "-i",
                &format!("testsrc=s={src},drawbox=c=black:t=fill,drawbox=x=iw-32:y=ih-32:w=32:h=32:c=white:t=fill"),
                "-vf", &filter, "-frames:v", "1", "-c:v", "pgm", "-threads", "1", "-f", "image2pipe", "pipe:1",
            ]).output().expect("CI requires FFmpeg");
            assert!(
                image.status.success(),
                "{}",
                String::from_utf8_lossy(&image.stderr)
            );
            let header = format!("P5\n{w} {h}\n255\n");
            let pixels = image
                .stdout
                .strip_prefix(header.as_bytes())
                .expect("scaled PGM header");
            assert_eq!(pixels.len(), w * h);
            assert!(
                pixels[0] < 20 && pixels[(h - 3) * w + w - 3] > 235,
                "lost far corner of {src}"
            );
        }
    }
}
