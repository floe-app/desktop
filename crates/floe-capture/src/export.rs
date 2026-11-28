//! Offline renderer. Decode → compose → encode is streamed, not buffered per take.
use super::{Process, Take, err, log_tail, program};
use floe_core::{
    Background, Camera, CameraPath, Rect, Scene, Vec2, auto_zoom_segments,
    camera::default_camera_spring,
    dither::{self, PixelFormat},
};
use serde::Deserialize;
use std::{
    fs,
    io::{self, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::Stdio,
};
#[derive(Deserialize)]
struct Stream {
    width: u32,
    height: u32,
}
#[derive(Deserialize)]
struct Format {
    duration: String,
}
#[derive(Deserialize)]
struct Report {
    streams: Vec<Stream>,
    format: Format,
}
pub(super) struct Source {
    w: u32,
    h: u32,
    pub duration: f64,
}
pub(super) fn probe(path: &Path) -> io::Result<Source> {
    let p = program("ffprobe")
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=width,height:format=duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|e| {
            err(format!(
                "Could not run ffprobe: {e}. Source: {}",
                path.display()
            ))
        })?;
    if !p.status.success() {
        return Err(err(format!("No readable video in {}", path.display())));
    }
    let r: Report = serde_json::from_slice(&p.stdout)?;
    let s = r.streams.first().ok_or_else(|| err("No video stream"))?;
    let d: f64 = r.format.duration.parse().map_err(err)?;
    if s.width == 0 || s.height == 0 || !d.is_finite() || d <= 0. || d > 86400. {
        return Err(err(
            "Invalid dimensions or duration; export supports takes up to 24 hours",
        ));
    }
    Ok(Source {
        w: s.width,
        h: s.height,
        duration: d,
    })
}

/// The UI uses the same scene rasterizer as the exporter. Background stays static, so
/// a stationary ordered-dither grid never swims underneath the recording.
pub fn backdrop(scene: &Scene, w: u32, h: u32) -> Vec<u8> {
    match &scene.background {
        Background::Dither(spec) => dither::render(spec, w, h, 0., PixelFormat::Rgba8),
        Background::Solid { color } => [color.r, color.g, color.b, 255].repeat((w * h) as usize),
        Background::Gradient { from, to, angle } => {
            let field = dither::Field::Linear { angle: *angle };
            let mut out = Vec::with_capacity((w * h * 4) as usize);
            for y in 0..h {
                for x in 0..w {
                    let t = field.tone(
                        (x as f32 + 0.5) / w as f32,
                        (y as f32 + 0.5) / h as f32,
                        w as f32 / h as f32,
                        0.,
                    );
                    let c = from.mix(*to, t);
                    out.extend([c.r, c.g, c.b, 255])
                }
            }
            out
        }
    }
}
struct FrameLayout {
    w: usize,
    h: usize,
    x: usize,
    y: usize,
    iw: usize,
    ih: usize,
    rows: Vec<(usize, usize)>,
    base: Vec<u8>,
}
impl FrameLayout {
    fn new(w: usize, h: usize, scene: &Scene) -> Self {
        let pad = (scene.padding.clamp(0., 0.25) * w.min(h) as f32).round();
        let area = Rect::new(0., 0., w as f32, h as f32)
            .inset(pad)
            .fit_aspect(w as f32 / h as f32);
        let (x, y, iw, ih) = (
            area.x.round() as usize,
            area.y.round() as usize,
            (area.w.round() as usize).max(1),
            (area.h.round() as usize).max(1),
        );
        let iw = iw.min(w - x);
        let ih = ih.min(h - y);
        let radius = scene.corner_radius.clamp(0., 0.08) * iw.min(ih) as f32;
        let rows = (0..ih)
            .map(|j| {
                let dy = (radius - (j.min(ih - 1 - j) as f32 + 0.5)).max(0.);
                let cut = (radius - (radius * radius - dy * dy).max(0.).sqrt()).round() as usize;
                (cut, iw - cut)
            })
            .collect();
        let mut base = backdrop(scene, w as u32, h as u32);
        let spread = (h.min(w) as f32 * 0.027).max(1.);
        for j in 0..h {
            for i in 0..w {
                let dx = (x as f32 - i as f32)
                    .max(i as f32 - (x + iw) as f32)
                    .max(0.);
                let sy = j as f32 - spread / 2.;
                let dy = (y as f32 - sy).max(sy - (y + ih) as f32).max(0.);
                let f = 1.
                    - scene.shadow.clamp(0., 1.)
                        * 0.45
                        * (1. - dx.hypot(dy) / spread).clamp(0., 1.);
                let idx = (j * w + i) * 4;
                for v in &mut base[idx..idx + 3] {
                    *v = (*v as f32 * f).round() as u8;
                }
            }
        }
        Self {
            w,
            h,
            x,
            y,
            iw,
            ih,
            rows,
            base,
        }
    }
    fn compose(&self, src: &[u8], cam: Camera, cursor: Option<Vec2>, size: f32, out: &mut [u8]) {
        out.copy_from_slice(&self.base);
        let view = cam.viewport();
        let xs: Vec<_> = (0..self.iw)
            .map(|x| {
                ((view.x + (x as f32 + 0.5) * view.w / self.iw as f32) * self.w as f32)
                    .clamp(0., (self.w - 1) as f32) as usize
            })
            .collect();
        for (y, &(a, b)) in self.rows.iter().enumerate() {
            let sy = (((view.y + (y as f32 + 0.5) * view.h / self.ih as f32) * self.h as f32)
                as usize)
                .min(self.h - 1);
            let line = (sy * self.w) * 4;
            let dst = ((self.y + y) * self.w + self.x) * 4;
            for (x, &sx) in xs.iter().enumerate().take(b).skip(a) {
                out[dst + x * 4..dst + x * 4 + 4]
                    .copy_from_slice(&src[line + sx * 4..line + sx * 4 + 4]);
            }
        }
        if let Some(p) = cursor {
            let p = cam.project(p);
            // Positions include both endpoints (Windows samples x / (width-1)).
            // At the right or bottom edge the hotspot is on the last pixel,
            // not one pixel past the frame. Keep off-viewport arrows clipped.
            let tipx = (p.x * (self.iw - 1) as f32).round() as i32;
            let tipy = (p.y * (self.ih - 1) as f32).round() as i32;
            if tipx >= self.iw as i32 || tipy >= self.ih as i32 {
                return;
            }
            let k = (self.h as f32 / 680. * size).clamp(0.75, 4.);
            for j in 0..(16. * k) as i32 {
                for i in 0..(12. * k) as i32 {
                    let u = i as f32 / k;
                    let v = j as f32 / k;
                    if u > 0.78 * v || (v > 11. && u > 3. + (16. - v) * 0.8) {
                        continue;
                    }
                    let (xx, yy) = (tipx + i, tipy + j);
                    if yy < 0 || yy >= self.ih as i32 {
                        continue;
                    }
                    let (a, b) = self.rows[yy as usize];
                    if xx < a as i32 || xx >= b as i32 {
                        continue;
                    }
                    let d = ((self.y + yy as usize) * self.w + self.x + xx as usize) * 4;
                    let ink = if u < 1.2 || u > 0.78 * v - 1.2 || v > 14. {
                        24
                    } else {
                        250
                    };
                    out[d..d + 4].copy_from_slice(&[ink, ink, ink, 255]);
                }
            }
        }
    }
}
/// Render a new MP4. A new exclusive directory and rename mean a failed or
/// concurrent render never truncates an existing export. The raw source is never changed.
pub fn export(dir: &Path, override_scene: Option<Scene>) -> io::Result<PathBuf> {
    let take: Take = serde_json::from_reader(fs::File::open(dir.join("take.json"))?)?;
    if take.version != 1 {
        return Err(err("Unsupported take format"));
    }
    let scene = override_scene.unwrap_or(take.scene);
    let input = dir.join("source.mkv");
    let src = probe(&input)?;
    let ratio = (1280. / src.w as f32).min(720. / src.h as f32).min(1.);
    let even = |n: u32| (((n as f32 * ratio).floor() as u32 / 2) * 2).max(2);
    let (w, h) = (even(src.w), even(src.h));
    let dims = format!("{w}x{h}");
    let fps = 30.;
    let cursor = take
        .pointer
        .smoothed(scene.cursor.smoothing, src.duration, fps);
    let seg = auto_zoom_segments(&take.pointer, &scene.zoom, src.duration, 1);
    let camera = CameraPath::build(src.duration, &seg, &cursor, &default_camera_spring(), fps);
    let draw_cursor = !take.pointer.is_empty();
    let layout = FrameLayout::new(w as usize, h as usize, &scene);
    let job = super::fresh_dir(&dir.join("renders"))?;
    let log = job.join("render.log");
    let partial = job.join("render.partial.mp4");
    let mut decode = Process(
        program("ffmpeg")
            .args(["-v", "error", "-xerror", "-nostdin", "-i"])
            .arg(&input)
            .args([
                "-map",
                "0:v:0",
                "-an",
                "-vf",
                &format!("fps=30,scale={w}:{h}"),
                "-pix_fmt",
                "rgba",
                "-threads",
                "2",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .stdout(Stdio::piped())
            .stderr(fs::File::create(job.join("decode.log"))?)
            .spawn()?,
    );
    let mut encode = Process(
        program("ffmpeg")
            .args([
                "-v",
                "error",
                "-n",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "rgba",
                "-video_size",
                &dims,
                "-framerate",
                "30",
                "-i",
                "pipe:0",
                "-an",
                "-c:v",
                "libx264",
                "-threads",
                "4",
                "-preset",
                "veryfast",
                "-crf",
                "18",
                "-pix_fmt",
                "yuv420p",
                "-movflags",
                "+faststart",
            ])
            .arg(&partial)
            .stdin(Stdio::piped())
            .stderr(fs::File::create(&log)?)
            .spawn()?,
    );
    let mut frames = BufReader::new(decode.0.stdout.take().unwrap());
    let mut sink = encode.0.stdin.take().unwrap();
    let mut frame = vec![0; w as usize * h as usize * 4];
    let mut out = frame.clone();
    let mut count = 0u64;
    while frames.read(&mut frame[..1])? == 1 {
        frames.read_exact(&mut frame[1..])?;
        let t = count as f64 / fps as f64;
        layout.compose(
            &frame,
            camera.at(t),
            draw_cursor.then(|| cursor.position_at(t)),
            scene.cursor.size,
            &mut out,
        );
        sink.write_all(&out)
            .map_err(|e| err(format!("Export failed: {e}. {}", log_tail(&log))))?;
        count += 1;
    }
    drop(sink);
    let decoded = decode.0.wait()?.success();
    let encoded = encode.0.wait()?.success();
    if !decoded || !encoded || count == 0 {
        return Err(err(format!(
            "No completed export. Inspect {}",
            job.display()
        )));
    }
    // The Matroska demuxer can report premature EOF yet return success. Our
    // silent capture has one video stream; the 30 fps conversion should span
    // its probed duration (one frame of tolerance for timestamp rounding).
    let expected = (src.duration * fps as f64).round() as u64;
    if count.abs_diff(expected) > 1 {
        return Err(err(format!(
            "Incomplete export: decoded {count} frames, expected about {expected}. Inspect {}",
            job.display()
        )));
    }
    let result = job.join("Floe.mp4");
    fs::rename(partial, &result)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_hotspot_is_visible_on_the_last_desktop_pixel() {
        let scene = floe_core::scene::preset("bare").unwrap().scene;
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
}

mod preview;
pub use preview::{PreviewFrame, preview};
