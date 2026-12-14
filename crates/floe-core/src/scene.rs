//! The look of a take: background, padding, corners, shadow, cursor and zoom. New
//! takes start full bleed; the studio's inspector changes the look, and export, the
//! still and playback all draw it the same way.

use serde::{Deserialize, Serialize};

use crate::{
    cursor::{CursorTrack, Smoothing},
    cuts::{CutRange, kept_segments, normalize_cuts, segments_duration},
    dither::{DitherSpec, Field, Rgba8},
    zoom::{ZoomConfig, ZoomSegment, auto_zoom_segments, max_zoom_scale, normalize_zooms},
};

/// What is drawn behind the recording.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Background {
    Solid {
        color: Rgba8,
    },
    /// `angle` in degrees, 0 = left to right.
    Gradient {
        from: Rgba8,
        to: Rgba8,
        angle: f32,
    },
    Dither(DitherSpec),
}

impl Background {
    /// Opaque RGBA pixels, `width * height * 4` bytes. Static, so it can be drawn
    /// once per export.
    pub fn render(&self, width: u32, height: u32) -> Vec<u8> {
        match self {
            Background::Dither(spec) => spec.render(width, height),
            Background::Solid { color } => {
                [color.r, color.g, color.b, 255].repeat((width * height) as usize)
            }
            Background::Gradient { from, to, angle } => {
                let ramp = Field::Linear { angle: *angle };
                let (w, h) = (width as f32, height as f32);
                let mut out = Vec::with_capacity((width * height * 4) as usize);
                for y in 0..height {
                    for x in 0..width {
                        let t = ramp.tone((x as f32 + 0.5) / w, (y as f32 + 0.5) / h, w / h);
                        let c = from.mix(*to, t);
                        out.extend([c.r, c.g, c.b, 255]);
                    }
                }
                out
            }
        }
    }
}

/// How the cursor is rendered on top of the recording.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CursorStyle {
    /// Size multiplier; `1.0` matches the system cursor.
    pub size: f32,
    pub smoothing: Smoothing,
    /// Draw an expanding ring on every click.
    pub click_ripple: bool,
}

impl Default for CursorStyle {
    fn default() -> Self {
        CursorStyle {
            size: 1.5,
            smoothing: Smoothing::Smooth,
            click_ripple: true,
        }
    }
}

/// The complete look of a take.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    /// Name of the version-1 preset the scene came from. Informational only.
    #[serde(default)]
    pub preset: Option<String>,
    pub background: Background,
    /// Space around the recording as a fraction of the canvas' short side.
    pub padding: f32,
    /// Corner radius as a fraction of the recording's short side.
    pub corner_radius: f32,
    /// Drop shadow strength, `0.0..=1.0`.
    pub shadow: f32,
    #[serde(default)]
    pub cursor: CursorStyle,
    #[serde(default)]
    pub zoom: ZoomConfig,
    /// Explicit zoom segments for this take. `None` generates segments from clicks via
    /// `zoom`, keeping version-1 takes unchanged on disk; `Some` holds user-edited
    /// segments saved in `take.json`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub zooms: Option<Vec<ZoomSegment>>,
    /// The part of the take that is kept, in seconds of the source. `None` keeps all
    /// of it; the source itself is never cut.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trim: Option<Trim>,
    /// Interior fragments removed from the kept span, in seconds of the source.
    /// Empty by default so version-1 takes serialise unchanged.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cuts: Vec<CutRange>,
}

/// Where a trimmed take starts and ends, in seconds of the source.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Trim {
    pub start: f64,
    pub end: f64,
}

impl Scene {
    pub const MAX_PADDING: f32 = 0.25;
    pub const MAX_CORNER_RADIUS: f32 = 0.08;
    /// Shortest span a trim keeps, in seconds.
    pub const MIN_KEPT: f64 = 0.2;

    /// The span of a take `duration` seconds long that playback and export use: the
    /// trim kept inside the take and at least [`Self::MIN_KEPT`] long, or the whole
    /// take.
    pub fn kept(&self, duration: f64) -> (f64, f64) {
        let duration = duration.max(0.);
        let Some(trim) = self.trim else {
            return (0., duration);
        };
        let min = Self::MIN_KEPT.min(duration);
        let start = trim.start.clamp(0., duration - min);
        let end = trim.end.clamp(start + min, duration);
        (start, end)
    }

    /// Ordered kept clip segments `(start, end)` after applying both outer [`Self::trim`]
    /// and any interior [`Self::cuts`]. Playback, timeline rendering and export all
    /// resolve kept clips through this single path.
    pub fn kept_segments(&self, duration: f64) -> Vec<(f64, f64)> {
        kept_segments(self.kept(duration), &self.cuts)
    }

    /// Normalised interior cut gaps inside [`Self::kept`].
    pub fn resolved_cuts(&self, duration: f64) -> Vec<CutRange> {
        normalize_cuts(self.cuts.clone(), self.kept(duration))
    }

    /// Total duration of the exported take after trim and interior cuts, in seconds.
    pub fn kept_duration(&self, duration: f64) -> f64 {
        segments_duration(&self.kept_segments(duration))
    }

    /// Zoom segments active for a take with `pointer` and `duration`. Preview,
    /// playback and export all resolve segments through this single path.
    pub fn resolve_zooms(&self, pointer: &CursorTrack, duration: f64) -> Vec<ZoomSegment> {
        match &self.zooms {
            Some(custom) => normalize_zooms(custom.clone(), duration),
            None => auto_zoom_segments(pointer, &self.zoom, duration, 1),
        }
    }

    /// Highest zoom magnification the scene can reach, used to choose source decode
    /// resolution before resampling zoomed frames.
    pub fn max_zoom_scale(&self) -> f32 {
        match &self.zooms {
            Some(custom) => max_zoom_scale(custom),
            None if self.zoom.enabled => self.zoom.scale.clamp(1.0, 4.0),
            None => 1.0,
        }
    }
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            preset: None,
            background: Background::Solid {
                color: Rgba8::rgb(0x000000),
            },
            padding: 0.0,
            corner_radius: 0.0,
            shadow: 0.0,
            cursor: CursorStyle::default(),
            zoom: ZoomConfig::default(),
            zooms: None,
            trim: None,
            cuts: Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The scene of a version-1 "Pack Ice" take, as written by the alpha.
    const PACK_ICE: &str = r##"{
        "preset": "pack-ice",
        "background": {"type":"dither", "field":{"kind":"floes", "scale":4.5, "speed":0.0, "seed":11},
            "mask":null, "matrix":"bayer4", "cell":4, "palette":["#070a0e", "#0f1a24", "#5cc8e8"],
            "gain":1.0, "bias":0.0},
        "padding":0.09, "corner_radius":0.022, "shadow":0.7,
        "cursor":{"size":1.5,"smoothing":"smooth","click_ripple":true},
        "zoom":{"enabled":true,"scale":2.0,"lead_in":0.45,"hold":1.6,"merge_gap":1.2}
    }"##;

    #[test]
    fn new_takes_are_full_bleed() {
        let scene = Scene::default();
        assert!(scene.preset.is_none());
        assert_eq!(
            (scene.padding, scene.corner_radius, scene.shadow),
            (0., 0., 0.)
        );
        assert_eq!(scene.background.render(2, 1), [0, 0, 0, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn version_1_scenes_round_trip_and_render() {
        let scene: Scene = serde_json::from_str(PACK_ICE).unwrap();
        assert!(matches!(scene.background, Background::Dither(_)));
        let json = serde_json::to_string(&scene).unwrap();
        assert_eq!(serde_json::from_str::<Scene>(&json).unwrap(), scene);
        let pixels = scene.background.render(64, 36);
        assert_eq!(pixels.len(), 64 * 36 * 4);
        assert!(pixels.as_chunks::<4>().0.iter().all(|p| p[3] == 255));
    }

    #[test]
    fn gradients_run_from_one_colour_to_the_other() {
        let gradient = Background::Gradient {
            from: Rgba8::rgb(0x000000),
            to: Rgba8::rgb(0xffffff),
            angle: 0.0,
        };
        let pixels = gradient.render(100, 1);
        assert!(pixels[0] < 5 && pixels[99 * 4] > 250);
    }

    #[test]
    fn old_files_without_optional_sections_still_load() {
        let json = r##"{
            "background": { "type": "solid", "color": "#101010" },
            "padding": 0.1, "corner_radius": 0.02, "shadow": 0.5
        }"##;
        let scene: Scene = serde_json::from_str(json).unwrap();
        assert_eq!(scene.cursor, CursorStyle::default());
        assert_eq!(scene.zoom, ZoomConfig::default());
    }

    #[test]
    fn the_kept_span_stays_inside_the_take_and_is_never_empty() {
        let mut scene = Scene::default();
        assert_eq!(scene.kept(10.), (0., 10.));
        scene.trim = Some(Trim { start: 2., end: 7. });
        assert_eq!(scene.kept(10.), (2., 7.));
        scene.trim = Some(Trim {
            start: -1.,
            end: 12.,
        });
        assert_eq!(scene.kept(10.), (0., 10.));
        scene.trim = Some(Trim { start: 5., end: 5. });
        let (start, end) = scene.kept(10.);
        assert!((end - start - Scene::MIN_KEPT).abs() < 1e-9);
        scene.trim = Some(Trim {
            start: 9.95,
            end: 10.,
        });
        let (start, end) = scene.kept(10.);
        assert!(end <= 10. && (end - start - Scene::MIN_KEPT).abs() < 1e-9);
    }

    #[test]
    fn untrimmed_scenes_save_without_a_trim_or_custom_zooms() {
        let json = serde_json::to_string(&Scene::default()).unwrap();
        assert!(!json.contains("trim"));
        assert!(!json.contains("zooms"));
        let back: Scene = serde_json::from_str(&json).unwrap();
        assert_eq!(back.trim, None);
        assert_eq!(back.zooms, None);
    }

    #[test]
    fn custom_zooms_round_trip_and_drive_max_scale() {
        use crate::{Vec2, ZoomFocus, ZoomOrigin, ZoomSegment};
        let mut scene = Scene::default();
        scene.zoom.enabled = false;
        scene.zooms = Some(vec![ZoomSegment {
            id: 7,
            start: 1.0,
            end: 3.0,
            scale: 2.75,
            focus: ZoomFocus::Fixed {
                point: Vec2::CENTER,
            },
            origin: ZoomOrigin::Manual,
        }]);
        let json = serde_json::to_string(&scene).unwrap();
        let back: Scene = serde_json::from_str(&json).unwrap();
        assert_eq!(back, scene);
        assert_eq!(back.max_zoom_scale(), 2.75);
        assert_eq!(back.resolve_zooms(&CursorTrack::new(), 10.0).len(), 1);
    }
}
