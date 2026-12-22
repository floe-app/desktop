//! Offline renderer. Decode → compose → encode is streamed, not buffered per take.
use crate::{
    err,
    take::Take,
    tools::{Process, program},
};
use floe_core::{
    Camera, CameraPath, CursorTrack, Rect, Scene, SmoothedCursor, Vec2, ZoomSegment,
    camera::default_camera_spring,
};
use rayon::prelude::*;
use serde::Deserialize;
use std::{
    fs,
    io::{self, Read, Write},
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
    /// When the track's first packet plays, on the file's clock.
    fn start(&self) -> Option<f64> {
        self.start_time
            .as_deref()
            .and_then(|t| t.parse().ok())
            .filter(|t: &f64| t.is_finite())
    }
    /// How long the track plays from its first packet. Matroska keeps when each track
    /// ends on the file's clock in a `DURATION` tag (`HH:MM:SS.nnnnnnnnn`), so a track
    /// that starts late is shorter than its tag says.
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
                    .map(|end| end - self.start().unwrap_or(0.))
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
    /// How far into the file the first video frame plays, when the microphone was heard
    /// before it. Every time in a take counts from its first frame, while FFmpeg's `-ss`
    /// counts from the file's earliest track.
    lead: f64,
    /// The take has a recorded audio track (microphone).
    audio: bool,
}
impl Source {
    /// The value for FFmpeg's `-ss` that reaches `t` seconds of the take.
    fn seek(&self, t: f64) -> String {
        format!("{:.6}", self.lead + t)
    }
}
pub(super) fn probe(path: &Path) -> io::Result<Source> {
    probe_with_log(path, None)
}
/// What a take's `source.mkv` holds, as far as an export's size depends on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SourceInfo {
    /// Width and height in pixels.
    pub size: (u32, u32),
    /// A microphone was recorded.
    pub audio: bool,
}
/// Read what a take's `source.mkv` holds with FFprobe. The source is not modified.
pub fn source_info(dir: &Path) -> io::Result<SourceInfo> {
    probe(&dir.join("source.mkv")).map(|s| SourceInfo {
        size: (s.w, s.h),
        audio: s.audio,
    })
}
/// Pixel size of a take's `source.mkv`, read with FFprobe. The source is not modified.
pub fn source_size(dir: &Path) -> io::Result<(u32, u32)> {
    source_info(dir).map(|s| s.size)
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
    let earliest = r
        .streams
        .iter()
        .filter_map(Stream::start)
        .fold(f64::INFINITY, f64::min);
    Ok(Source {
        w,
        h,
        duration: d,
        video_start: s.start(),
        lead: s.start().map_or(0., |start| start - earliest),
        audio: r.streams.iter().any(|s| s.codec_type == "audio"),
    })
}

/// The zoom segments the camera follows in the take in `dir` with `scene` applied.
/// Export, preview and playback all plan the same ones.
pub fn zoom_segments(dir: &Path, scene: &Scene) -> io::Result<Vec<ZoomSegment>> {
    let take = Take::read(dir)?;
    Ok(scene.resolve_zooms(&take.pointer, take.duration))
}

/// The planned camera and pointer for a take: the smoothed pointer path, the zoom
/// segments from its clicks or timeline edits, and the camera that follows both.
/// Export and preview share it, so a preview frame shows the camera the export uses.
struct Motion {
    cursor: SmoothedCursor,
    camera: CameraPath,
    draw_cursor: bool,
    /// The take's clicks when the scene shows them.
    clicks: Option<CursorTrack>,
}
impl Motion {
    /// Plan up to `until` seconds of a take that lasts `duration` seconds. The pointer
    /// is smoothed one second beyond `until` (never past the end), zoom segments come
    /// from the scene (custom segments when edited, else clicks across the whole take).
    fn new(pointer: &CursorTrack, scene: &Scene, duration: f64, until: f64, fps: f32) -> Self {
        let cursor = pointer.smoothed(scene.cursor.smoothing, (until + 1.).min(duration), fps);
        let segments = scene.resolve_zooms(pointer, duration);
        let camera = CameraPath::build(until, &segments, &cursor, &default_camera_spring(), fps);
        let clicks = (scene.cursor.click_ripple && !pointer.is_empty()).then(|| CursorTrack {
            samples: Vec::new(),
            clicks: pointer.clicks.clone(),
        });
        Self {
            cursor,
            camera,
            draw_cursor: !pointer.is_empty(),
            clicks,
        }
    }
    fn camera(&self, t: f64) -> Camera {
        self.camera.at(t)
    }
    /// Where to draw the pointer, or `None` when the source already shows it.
    fn cursor(&self, t: f64) -> Option<Vec2> {
        self.draw_cursor.then(|| self.cursor.position_at(t))
    }
    /// The ring of a recent click and how far it has grown, centred where the drawn
    /// pointer was at the click so it sits under the arrow, not ahead of it.
    fn ripple(&self, t: f64) -> Option<(Vec2, f32)> {
        let ripple = self.clicks.as_ref()?.ripple_at(t)?;
        Some((self.cursor.position_at(ripple.t), ripple.progress))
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
    /// Size of the decoded frames passed to `compose`. Equal to the output size
    /// unless the exporter decodes larger so zoomed frames show real source
    /// detail instead of an upscaled copy of an already downscaled frame.
    sw: usize,
    sh: usize,
}
impl FrameLayout {
    /// Composes from decoded frames of `sw`×`sh` pixels instead of the output size.
    fn with_source(mut self, sw: usize, sh: usize) -> Self {
        self.sw = sw.max(1);
        self.sh = sh.max(1);
        self
    }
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
            sw: w,
            sh: h,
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
    #[cfg(test)]
    fn compose(&self, src: &[u8], cam: Camera, cursor: Option<Vec2>, size: f32, out: &mut [u8]) {
        self.compose_in_bands(src, cam, cursor, size, out, BAND_ROWS);
    }
    /// The frame `motion` shows at `t` seconds: export, preview and playback all draw
    /// it this way, so the studio shows what export writes.
    fn compose_frame(&self, src: &[u8], motion: &Motion, t: f64, size: f32, out: &mut [u8]) {
        let cam = self.settled(motion.camera(t));
        self.compose_in_bands(src, cam, None, size, out, BAND_ROWS);
        if let Some(ripple) = motion.ripple(t) {
            self.draw_ripple(cam, ripple, size, out);
        }
        if let Some(p) = motion.cursor(t) {
            self.draw_cursor(cam, p, size, out);
        }
    }
    /// `compose`, with the output split into bands of `band_rows` rows that render in
    /// parallel. The result does not depend on the split.
    fn compose_in_bands(
        &self,
        src: &[u8],
        cam: Camera,
        cursor: Option<Vec2>,
        size: f32,
        out: &mut [u8],
        band_rows: usize,
    ) {
        let cam = self.settled(cam);
        let same_size = (self.sw, self.sh) == (self.w, self.h);
        if self.base.is_none() && cam == Camera::IDENTITY && same_size {
            out.copy_from_slice(src);
        } else {
            // Separable Catmull-Rom resampling, widened by the footprint when the
            // output is smaller than the source. Bilinear blurs fine detail by an
            // amount that depends on the sub-pixel offset, so during slow camera
            // moves text pulsed between soft and sharp; nearest-pixel sampling
            // duplicates and drops rows and columns, and those seams crawl.
            let view = cam.viewport();
            let xs = taps(view.x, view.w, self.iw, self.sw);
            let ys = taps(view.y, view.h, self.ih, self.sh);
            let line = self.w * 4;
            out.par_chunks_mut(band_rows.max(1) * line)
                .enumerate()
                .for_each(|(i, band)| self.compose_band(src, &xs, &ys, i * band_rows.max(1), band));
        }
        if let Some(p) = cursor {
            self.draw_cursor(cam, p, size, out);
        }
    }
    /// Scale of pointer marks for a frame this tall at cursor size `size`.
    fn mark_scale(&self, size: f32) -> f32 {
        (self.h as f32 / 680. * size).clamp(0.75, 4.)
    }
    /// The arrow with its hotspot at `p`, a position on the recorded surface.
    fn draw_cursor(&self, cam: Camera, p: Vec2, size: f32, out: &mut [u8]) {
        let p = cam.project(p);
        // Positions include both endpoints (Windows samples x / (width-1)).
        // At the right or bottom edge the hotspot is on the last pixel,
        // not one pixel past the frame. Keep off-viewport arrows clipped.
        let tipx = (p.x * (self.iw - 1) as f32).round() as i32;
        let tipy = (p.y * (self.ih - 1) as f32).round() as i32;
        if tipx >= self.iw as i32 || tipy >= self.ih as i32 {
            return;
        }
        let k = self.mark_scale(size);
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
    /// A click ring centred on `p`, `progress` of the way through its life: it grows
    /// quickly, then slows and fades. A light ring with a dark rim, like the arrow, so
    /// it reads on light and dark screens alike.
    fn draw_ripple(&self, cam: Camera, (p, progress): (Vec2, f32), size: f32, out: &mut [u8]) {
        let progress = progress.clamp(0., 1.);
        let fade = (1. - progress) * (1. - progress);
        if fade < 0.01 {
            return;
        }
        let p = cam.project(p);
        let cx = p.x * (self.iw - 1) as f32;
        let cy = p.y * (self.ih - 1) as f32;
        let k = self.mark_scale(size);
        let grown = 1. - (1. - progress).powi(3);
        let radius = k * (4. + 16. * grown);
        let half = k * (1.4 - 0.6 * progress);
        let rim = half + 0.9 * k;
        let reach = radius + rim + 1.;
        let span = |c: f32, len: usize| {
            let lo = (c - reach).floor().max(0.) as usize;
            let hi = ((c + reach).ceil().max(0.) as usize + 1).min(len);
            lo..hi
        };
        let columns = span(cx, self.iw);
        for yy in span(cy, self.ih) {
            let (a, b) = self.rows[yy];
            let dy = yy as f32 - cy;
            for xx in columns.start.max(a)..columns.end.min(b) {
                let off = ((xx as f32 - cx).hypot(dy) - radius).abs();
                let light = (half - off + 0.5).clamp(0., 1.);
                let dark = ((rim - off + 0.5).clamp(0., 1.) - light).max(0.);
                if light <= 0. && dark <= 0. {
                    continue;
                }
                let d = ((self.y + yy) * self.w + self.x + xx) * 4;
                for v in &mut out[d..d + 3] {
                    let shaded = *v as f32 * (1. - 0.45 * dark * fade);
                    *v = (shaded + (250. - shaded) * light * fade * 0.85).round() as u8;
                }
            }
        }
    }
    /// Output rows `top..` of a frame, as many as `out` holds: the backdrop, then the
    /// resampled source where the matte is open. A band reads only `src` and the
    /// layout, so bands render at the same time on different cores.
    fn compose_band(&self, src: &[u8], xs: &Filter, ys: &Filter, top: usize, out: &mut [u8]) {
        let line = self.w * 4;
        let rows = out.len() / line;
        if let Some(base) = &self.base {
            out.copy_from_slice(&base[top * line..(top + rows) * line]);
        }
        let inner = top.saturating_sub(self.y).min(self.ih)
            ..(top + rows).saturating_sub(self.y).min(self.ih);
        if inner.is_empty() {
            return;
        }
        let stride = self.sw * 4;
        // Source columns the viewport reads, blended vertically once per row.
        let first = xs.span.0 * 4;
        let end = xs.span.1 * 4;
        let mut blend = vec![0i32; end - first];
        for y in inner {
            let (a, b) = self.rows[y];
            let (src_top, weights) = ys.tap(y);
            blend.fill(0);
            for (k, &wy) in weights.iter().enumerate() {
                let at = (src_top + k) * stride;
                for (v, &s) in blend.iter_mut().zip(&src[at + first..at + end]) {
                    *v += s as i32 * wy;
                }
            }
            let row = &mut out[((self.y + y - top) * self.w + self.x) * 4..][..self.iw * 4];
            for x in a..b {
                let (left, weights) = xs.tap(x);
                let base = left * 4 - first;
                let mut sum = [0i64; 4];
                for (k, &wx) in weights.iter().enumerate() {
                    for (c, s) in sum.iter_mut().enumerate() {
                        *s += blend[base + k * 4 + c] as i64 * wx as i64;
                    }
                }
                for (c, s) in sum.iter().enumerate() {
                    row[x * 4 + c] =
                        ((s + (1 << (2 * ONE_BITS - 1))) >> (2 * ONE_BITS)).clamp(0, 255) as u8;
                }
            }
        }
    }
}
/// Rows per parallel band in `compose`: small enough that a 1080p frame splits into
/// dozens of tasks for every core to share, large enough that a band amortizes its
/// task and its blend buffer.
const BAND_ROWS: usize = 16;
/// Fixed-point precision of filter weights: a weight of 1.0 is `1 << ONE_BITS`.
const ONE_BITS: u32 = 14;

/// The resampling filter along one axis: for each output pixel, a run of
/// consecutive source pixels and their weights (fixed point, summing to 1.0).
struct Filter {
    /// Per output pixel: first source pixel, offset into `weights`, tap count.
    taps: Vec<(usize, usize, usize)>,
    weights: Vec<i32>,
    /// Source pixels read by any tap: `span.0..span.1`.
    span: (usize, usize),
}
impl Filter {
    fn tap(&self, i: usize) -> (usize, &[i32]) {
        let (first, at, len) = self.taps[i];
        (first, &self.weights[at..at + len])
    }
}

/// Catmull-Rom cubic: interpolates (passes through every sample), reproduces
/// linear ramps exactly and keeps far more fine detail than bilinear at
/// half-pixel offsets, so sharpness barely changes as the camera drifts.
fn catmull_rom(x: f64) -> f64 {
    let x = x.abs();
    if x < 1. {
        (1.5 * x - 2.5) * x * x + 1.
    } else if x < 2. {
        ((-0.5 * x + 2.5) * x - 4.) * x + 2.
    } else {
        0.
    }
}

/// The filter for `out` output pixels showing the surface span `start..start + span`
/// of a source `src` pixels long. Pixel centres map to pixel centres, so the rest
/// view of a same-size source samples every source pixel exactly. When one output
/// pixel covers more than one source pixel the kernel widens with it, which
/// averages instead of skipping source pixels (no aliasing, no shimmer).
fn taps(start: f32, span: f32, out: usize, src: usize) -> Filter {
    let one = (1i32 << ONE_BITS) as f64;
    let last = src as isize - 1;
    let step = span as f64 * src as f64 / out as f64;
    let width = step.max(1.);
    let radius = 2. * width;
    let mut filter = Filter {
        taps: Vec::with_capacity(out),
        weights: Vec::with_capacity(out * (2 * radius.ceil() as usize + 1)),
        span: (usize::MAX, 0),
    };
    let mut local = Vec::new();
    for i in 0..out {
        // Output pixel centre in source pixel-centre coordinates.
        let pos = (start as f64 + (i as f64 + 0.5) * span as f64 / out as f64) * src as f64 - 0.5;
        let lo = (pos - radius).ceil() as isize;
        let hi = (pos + radius).floor() as isize;
        let first = lo.clamp(0, last) as usize;
        let end = hi.clamp(0, last) as usize + 1;
        local.clear();
        local.resize(end - first, 0f64);
        for k in lo..=hi {
            let w = catmull_rom((k as f64 - pos) / width);
            if w != 0. {
                // Pixels past the edge repeat the edge pixel.
                local[k.clamp(0, last) as usize - first] += w;
            }
        }
        let total: f64 = local.iter().sum();
        let at = filter.weights.len();
        let mut sum = 0;
        for &w in &local {
            let w = (w / total * one).round() as i32;
            filter.weights.push(w);
            sum += w;
        }
        // Put the rounding error on the heaviest tap so flat areas stay exact.
        let run = &mut filter.weights[at..];
        if let Some(big) = (0..run.len()).max_by_key(|&k| run[k]) {
            run[big] += (1 << ONE_BITS) - sum;
        }
        filter.taps.push((first, at, end - first));
        filter.span = (filter.span.0.min(first), filter.span.1.max(end));
    }
    if out == 0 {
        filter.span = (0, 0);
    }
    filter
}

mod options;
mod render;
mod yuv;
pub use options::{
    ExportFormat, ExportOptions, ExportPlan, GIF_FRAME_RATES, existing_export, export_frame_rates,
    export_frame_rates_for, export_resolutions,
};
pub use render::{ExportProgress, export, export_as, export_as_with_publish, export_with};

#[cfg(test)]
mod tests;

mod preview;
pub use preview::{PreviewFrame, preview, thumbnail};
mod playback;
pub use playback::{Next, Playback};
use preview::frame_time;
