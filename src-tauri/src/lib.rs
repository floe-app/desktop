use scap::{
    capturer::{Capturer, Options, Resolution},
    frame::{Frame, FrameType},
};
use std::{
    io::Write,
    process::{Command, Stdio},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const FPS: u32 = 60;
const RECORD_SECONDS: u64 = 5;

fn record_screen_sync() -> Result<String, String> {
    // check capture support and permission
    if !scap::is_supported() {
        return Err("screen capture isn't supported".into());
    }

    if !scap::has_permission() && !scap::request_permission() {
        return Err("screen capture permission denied".into());
    }

    // configure scap to capture 720p frames
    let options = Options {
        fps: FPS,
        target: None,
        show_cursor: true,
        show_highlight: true,
        output_type: FrameType::BGRAFrame,
        output_resolution: Resolution::_720p,
        ..Default::default()
    };

    // create the capturer and get the output dimensions
    let mut capturer = Capturer::build(options).map_err(|error| error.to_string())?;
    let [width, height] = capturer.get_output_frame_size();

    // create a unique video path in the system temporary directory
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|error| error.to_string())?
        .as_millis();
    let path = std::env::temp_dir().join(format!("floe-{timestamp}.mp4"));

    // start ffmpeg to encode raw frames as an mp4
    let fps = FPS.to_string();
    let mut ffmpeg = Command::new("ffmpeg")
        .args([
            "-y",
            "-loglevel",
            "error",
            "-f",
            "rawvideo",
            "-pixel_format",
            "bgra",
        ])
        .arg("-video_size")
        .arg(format!("{width}x{height}"))
        .args([
            "-framerate",
            fps.as_str(),
            "-i",
            "pipe:0",
            "-an",
            "-c:v",
            "libx264",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&path)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|error| format!("couldn't start ffmpeg: {error}"))?;

    let mut ffmpeg_input = ffmpeg.stdin.take().ok_or("couldn't open ffmpeg input")?;

    // capture frames and feed them to ffmpeg for five seconds
    capturer.start_capture();
    let start = Instant::now();

    let capture_result = (|| {
        while start.elapsed() < Duration::from_secs(RECORD_SECONDS) {
            let frame = capturer
                .get_next_frame()
                .map_err(|error| error.to_string())?;

            match frame {
                Frame::BGRA(frame) => ffmpeg_input
                    .write_all(&frame.data)
                    .map_err(|error| error.to_string())?,
                Frame::BGRx(frame) => ffmpeg_input
                    .write_all(&frame.data)
                    .map_err(|error| error.to_string())?,
                _ => return Err("scap returned an unexpected frame format".into()),
            }
        }

        Ok::<(), String>(())
    })();

    // stop capture and close ffmpeg input so it can finish the video
    capturer.stop_capture();
    drop(ffmpeg_input);

    // remove the partial video if capturing failed
    if let Err(error) = capture_result {
        let _ = ffmpeg.wait_with_output();
        let _ = std::fs::remove_file(&path);
        return Err(error);
    }

    // wait for ffmpeg and report its error if encoding failed
    let output = ffmpeg
        .wait_with_output()
        .map_err(|error| error.to_string())?;

    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        let _ = std::fs::remove_file(&path);
        return Err(format!("ffmpeg failed: {error}"));
    }

    // return the saved video's path to the frontend
    Ok(path.to_string_lossy().into_owned())
}

#[tauri::command]
async fn record_screen() -> Result<String, String> {
    // run blocking capture work without freezing the app's ui
    tauri::async_runtime::spawn_blocking(record_screen_sync)
        .await
        .map_err(|error| error.to_string())?
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|_app| {
            // set the native window theme to dark on linux
            #[cfg(target_os = "linux")]
            let _ = _app.handle().set_theme(Some(tauri::Theme::Dark));

            Ok(())
        })
        .plugin(tauri_plugin_opener::init())
        .invoke_handler(tauri::generate_handler![record_screen])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
