//! Offline renderer. Decode → compose → encode is streamed, not buffered per take.
use super::{Process, Take, err, program};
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
    codec_type: String,
    width: Option<u32>,
    height: Option<u32>,
    duration: Option<String>,
    start_time: Option<String>,
    #[serde(default)]
    tags: std::collections::BTreeMap<String, String>,
}
impl Stream {
    /// Matroska keeps per-track durations in a `DURATION` tag (`HH:MM:SS.nnnnnnnnn`).
    fn duration(&self) -> Option<f64> {
        let clock = |text: &str| {
            let mut seconds = 0.;
            for part in text.trim().split(':') {
                seconds = seconds * 60. + part.parse::<f64>().ok()?;
            }
            Some(seconds)
        };
        self.duration
            .as_deref()
            .and_then(|d| d.parse().ok())
            .or_else(|| {
                self.tags
                    .iter()
                    .find(|(k, _)| k.to_ascii_uppercase().starts_with("DURATION"))
                    .and_then(|(_, v)| clock(v))
            })
            .filter(|d: &f64| d.is_finite() && *d > 0.)
    }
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
    /// Length of the video stream. A microphone track may run a little longer or shorter.
    pub duration: f64,
    pub video_start: Option<f64>,
    /// The take has a recorded audio track (microphone).
    audio: bool,
}
pub(super) fn probe(path: &Path) -> io::Result<Source> {
    probe_with_log(path, None)
}
/// Pixel size of a take's `source.mkv`, read with FFprobe. The source is not modified.
pub fn source_size(dir: &Path) -> io::Result<(u32, u32)> {
    probe(&dir.join("source.mkv")).map(|s| (s.w, s.h))
}
fn probe_with_log(path: &Path, log: Option<&fs::File>) -> io::Result<Source> {
    // Avoid including the take directory in ordinary FFprobe diagnostics.
    let mut cmd = program("ffprobe");
    if let Some(log) = log {
        cmd.stderr(log.try_clone()?);
    }
    if let Some(dir) = path.parent().filter(|dir| !dir.as_os_str().is_empty()) {
        cmd.current_dir(dir);
    }
    let p = cmd
        .args([
            "-v",
            "error",
            "-show_entries",
            "stream=codec_type,width,height,duration,start_time:stream_tags=DURATION:format=duration",
            "-of",
            "json",
        ])
        .arg(
            path.file_name()
                .ok_or_else(|| err("Missing source filename"))?,
        )
        .output()
        .map_err(|e| err(format!("Could not run ffprobe: {e}")))?;
    if !p.status.success() {
        return Err(err(format!(
            "No readable video in source.mkv (ffprobe {})",
            p.status
        )));
    }
    let r: Report = serde_json::from_slice(&p.stdout)?;
    let s = r
        .streams
        .iter()
        .find(|s| s.codec_type == "video")
        .ok_or_else(|| err("No video stream"))?;
    let format: f64 = r.format.duration.parse().map_err(err)?;
    let d = s.duration().unwrap_or(format);
    let (w, h) = (s.width.unwrap_or(0), s.height.unwrap_or(0));
    if w == 0 || h == 0 || !d.is_finite() || d <= 0. || d > 86400. {
        return Err(err(
            "Invalid dimensions or duration; export supports takes up to 24 hours",
        ));
    }
    Ok(Source {
        w,
        h,
        duration: d,
        video_start: s
            .start_time
            .as_ref()
            .and_then(|t| t.parse::<f64>().ok())
            .filter(|v| v.is_finite()),
        audio: r.streams.iter().any(|s| s.codec_type == "audio"),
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
    base: Option<Vec<u8>>,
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
        // If even a zoomed frame covers every pixel, there is no matte to render.
        let full_bleed = (x, y, iw, ih) == (0, 0, w, h) && radius == 0.;
        let base = (!full_bleed).then(|| {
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
            base
        });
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
        if self.base.is_none() && cam == Camera::IDENTITY {
            out.copy_from_slice(src);
        } else {
            if let Some(base) = &self.base {
                out.copy_from_slice(base);
            }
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
mod render;
pub use render::export;

#[cfg(test)]
mod tests;

mod preview;
pub use preview::{PreviewFrame, preview};
