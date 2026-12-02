//! Offline renderer. Decode → compose → encode is streamed, not buffered per take.
use crate::{
    err,
    take::Take,
    tools::{Process, program},
};
use floe_core::{
    Camera, CameraPath, CursorTrack, Rect, Scene, SmoothedCursor, Vec2, auto_zoom_segments,
    camera::default_camera_spring,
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

/// The planned camera and pointer for a take: the smoothed pointer path, the zoom
/// segments from its clicks, and the camera that follows both. Export and preview
/// share it, so a preview frame shows the camera the export will use.
struct Motion {
    cursor: SmoothedCursor,
    camera: CameraPath,
    draw_cursor: bool,
}
impl Motion {
    /// Plan up to `until` seconds of a take that lasts `duration` seconds. The pointer
    /// is smoothed one second beyond `until` (never past the end), zoom segments come
    /// from every click in the take.
    fn new(pointer: &CursorTrack, scene: &Scene, duration: f64, until: f64, fps: f32) -> Self {
        let cursor = pointer.smoothed(scene.cursor.smoothing, (until + 1.).min(duration), fps);
        let segments = auto_zoom_segments(pointer, &scene.zoom, duration, 1);
        let camera = CameraPath::build(until, &segments, &cursor, &default_camera_spring(), fps);
        Self {
            cursor,
            camera,
            draw_cursor: !pointer.is_empty(),
        }
    }
    fn camera(&self, t: f64) -> Camera {
        self.camera.at(t)
    }
    /// Where to draw the pointer, or `None` when the source already shows it.
    fn cursor(&self, t: f64) -> Option<Vec2> {
        self.draw_cursor.then(|| self.cursor.position_at(t))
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
        let pad = (scene.padding.clamp(0., Scene::MAX_PADDING) * w.min(h) as f32).round();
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
        let radius = scene.corner_radius.clamp(0., Scene::MAX_CORNER_RADIUS) * iw.min(ih) as f32;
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
            let mut base = scene.background.render(w as u32, h as u32);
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
    /// A camera this close to rest moves no output pixel by more than a quarter, so it is
    /// drawn as the rest view. This keeps a settling zoom-out from leaving the frame softly
    /// resampled for a moment before it snaps back to the sharp source.
    fn settled(&self, cam: Camera) -> Camera {
        let view = cam.viewport();
        let (w, h) = (self.w as f32, self.h as f32);
        let drift = (view.x * w)
            .abs()
            .max(((view.x + view.w - 1.) * w).abs())
            .max((view.y * h).abs())
            .max(((view.y + view.h - 1.) * h).abs());
        if drift < 0.25 { Camera::IDENTITY } else { cam }
    }
    fn compose(&self, src: &[u8], cam: Camera, cursor: Option<Vec2>, size: f32, out: &mut [u8]) {
        let cam = self.settled(cam);
        if self.base.is_none() && cam == Camera::IDENTITY {
            out.copy_from_slice(src);
        } else {
            if let Some(base) = &self.base {
                out.copy_from_slice(base);
            }
            // Bilinear sampling. Nearest-pixel sampling duplicates and drops source rows
            // and columns, and while the camera moves those seams crawl across the frame.
            let view = cam.viewport();
            let xs = taps(view.x, view.w, self.iw, self.w);
            let ys = taps(view.y, view.h, self.ih, self.h);
            let stride = self.w * 4;
            // Source columns the viewport reads, blended vertically once per row.
            let first = xs.first().map_or(0, |t| t.a) * 4;
            let end = xs.last().map_or(0, |t| t.b + 1) * 4;
            let mut blend = vec![0u32; end - first];
            for (y, (&(a, b), ty)) in self.rows.iter().zip(&ys).enumerate() {
                let top = &src[ty.a * stride + first..ty.a * stride + end];
                let bottom = &src[ty.b * stride + first..ty.b * stride + end];
                let (y0, y1) = (256 - ty.wb, ty.wb);
                for ((v, &t), &u) in blend.iter_mut().zip(top).zip(bottom) {
                    *v = t as u32 * y0 + u as u32 * y1;
                }
                let row = &mut out[((self.y + y) * self.w + self.x) * 4..][..self.iw * 4];
                let (pixels, _) = row[a * 4..b * 4].as_chunks_mut::<4>();
                for (pixel, tx) in pixels.iter_mut().zip(&xs[a..b]) {
                    let (x0, x1) = (256 - tx.wb, tx.wb);
                    let left = &blend[tx.a * 4 - first..][..4];
                    let right = &blend[tx.b * 4 - first..][..4];
                    for ((p, &l), &r) in pixel.iter_mut().zip(left).zip(right) {
                        *p = ((l * x0 + r * x1 + 32768) >> 16) as u8;
                    }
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
/// One output column or row of the bilinear sampler: the two nearest source pixels
/// and the weight of the second one, in 256ths.
#[derive(Clone, Copy)]
struct Tap {
    a: usize,
    b: usize,
    wb: u32,
}

/// Taps for `out` output pixels showing the surface span `start..start + span`
/// of a source `src` pixels long. Pixel centres map to pixel centres, so the rest
/// view samples every source pixel exactly.
fn taps(start: f32, span: f32, out: usize, src: usize) -> Vec<Tap> {
    let last = (src - 1) as f64;
    (0..out)
        .map(|i| {
            let pos = ((start as f64 + (i as f64 + 0.5) * span as f64 / out as f64) * src as f64
                - 0.5)
                .clamp(0., last);
            let a = pos.floor() as usize;
            Tap {
                a,
                b: (a + 1).min(src - 1),
                wb: ((pos - a as f64) * 256.).round() as u32,
            }
        })
        .collect()
}

mod render;
pub use render::export;

#[cfg(test)]
mod tests;

mod preview;
pub use preview::{PreviewFrame, preview};
