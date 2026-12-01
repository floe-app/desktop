//! Framing of a take. New takes are full bleed; padding, corners, shadows and
//! backgrounds come only from version-1 takes, which still export as recorded.

use serde::{Deserialize, Serialize};

use crate::{
    cursor::Smoothing,
    dither::{DitherSpec, Field, Rgba8},
    zoom::ZoomConfig,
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
}

impl Scene {
    pub const MAX_PADDING: f32 = 0.25;
    pub const MAX_CORNER_RADIUS: f32 = 0.08;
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
}
