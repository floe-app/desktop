//! Version-1 framing metadata. New takes are full bleed; the old scene
//! definitions remain available for reading and reproducing earlier projects.

use floe_dither::{DitherSpec, Field, Matrix, Palette, Rgba8};
use serde::{Deserialize, Serialize};

use crate::{cursor::Smoothing, zoom::ZoomConfig};

/// What is drawn behind the recording.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Background {
    /// A single flat colour.
    Solid { color: Rgba8 },
    /// A smooth two-colour gradient; `angle` in degrees, `0` = left→right.
    Gradient { from: Rgba8, to: Rgba8, angle: f32 },
    /// A dithered procedural texture.
    Dither(DitherSpec),
}

impl Background {
    /// A representative colour, used for small swatches and letterboxing.
    pub fn base_color(&self) -> Rgba8 {
        match self {
            Background::Solid { color } => *color,
            Background::Gradient { from, .. } => *from,
            Background::Dither(spec) => spec.palette.paper(),
        }
    }
}

/// How the cursor is rendered on top of the recording.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CursorStyle {
    /// Size multiplier; `1.0` matches the system cursor.
    pub size: f32,
    /// Spring smoothing applied to the pointer path.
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

/// The complete look of a shot.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Scene {
    /// Id of the preset this scene started from, if any. Purely informative:
    /// editing a scene does not change the preset.
    #[serde(default)]
    pub preset: Option<String>,
    pub background: Background,
    /// Space around the recording as a fraction of the canvas' short side
    /// (`0.0` = edge to edge, `0.25` = very airy).
    pub padding: f32,
    /// Corner radius of the recording as a fraction of its short side.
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

/// A named, ready-made scene.
#[derive(Clone, Debug, PartialEq)]
pub struct ScenePreset {
    /// Stable identifier stored in project files.
    pub id: &'static str,
    pub name: &'static str,
    /// One line that tells the user when to reach for this scene.
    pub tagline: &'static str,
    pub scene: Scene,
}

// Brand inks shared by the presets.
const ABYSS: Rgba8 = Rgba8::rgb(0x070a0e);
const DEEP: Rgba8 = Rgba8::rgb(0x0f1a24);
const GLACIER: Rgba8 = Rgba8::rgb(0x5cc8e8);
const ICE: Rgba8 = Rgba8::rgb(0xe6f2f7);
const EMBER: Rgba8 = Rgba8::rgb(0xff6a3d);

/// Historical presets. Keep identifiers and values stable for version-1 projects.
pub fn presets() -> Vec<ScenePreset> {
    let scene =
        |id: &'static str, background: Background, padding: f32, radius: f32, shadow: f32| Scene {
            preset: Some(id.to_owned()),
            background,
            padding,
            corner_radius: radius,
            shadow,
            cursor: CursorStyle::default(),
            zoom: ZoomConfig::default(),
        };
    let dither = |field: Field, matrix: Matrix, cell: u32, stops: &[Rgba8]| {
        Background::Dither(
            DitherSpec::new(field, Palette::new(stops.iter().copied()))
                .matrix(matrix)
                .cell(cell),
        )
    };

    vec![
        ScenePreset {
            id: "blue-hour",
            name: "Blue Hour",
            tagline: "A quiet indigo gradient that keeps the focus on your recording.",
            scene: scene(
                "blue-hour",
                Background::Gradient {
                    from: Rgba8::rgb(0x181d38),
                    to: Rgba8::rgb(0x516e93),
                    angle: 32.0,
                },
                0.085,
                0.02,
                0.55,
            ),
        },
        ScenePreset {
            id: "pack-ice",
            name: "Pack Ice",
            tagline: "Drifting halftone floes for a graphic frame.",
            scene: scene(
                "pack-ice",
                dither(
                    Field::Floes {
                        scale: 4.5,
                        speed: 0.0,
                        seed: 11,
                    },
                    Matrix::Bayer4,
                    4,
                    &[ABYSS, DEEP, GLACIER],
                ),
                0.09,
                0.022,
                0.7,
            ),
        },
        ScenePreset {
            id: "polar-night",
            name: "Polar Night",
            tagline: "Soft dithered fog for calm product demos.",
            scene: scene(
                "polar-night",
                dither(
                    Field::Drift {
                        scale: 2.2,
                        speed: 0.0,
                        seed: 4,
                    },
                    Matrix::Bayer8,
                    3,
                    &[ABYSS, Rgba8::rgb(0x16304a), Rgba8::rgb(0x7fb6d9)],
                ),
                0.1,
                0.022,
                0.8,
            ),
        },
        ScenePreset {
            id: "meltwater",
            name: "Meltwater",
            tagline: "A clean gradient when texture would distract.",
            scene: scene(
                "meltwater",
                Background::Gradient {
                    from: Rgba8::rgb(0x0b3954),
                    to: GLACIER,
                    angle: 35.0,
                },
                0.08,
                0.02,
                0.6,
            ),
        },
        ScenePreset {
            id: "ember",
            name: "Ember",
            tagline: "Warm plasma for launch videos that need energy.",
            scene: scene(
                "ember",
                dither(
                    Field::Waves {
                        frequency: 7.0,
                        speed: 0.0,
                    },
                    Matrix::Bayer4,
                    4,
                    &[Rgba8::rgb(0x120806), Rgba8::rgb(0x7a2414), EMBER],
                ),
                0.09,
                0.022,
                0.75,
            ),
        },
        ScenePreset {
            id: "paper",
            name: "Paper",
            tagline: "Light and editorial. Great for docs and changelogs.",
            scene: scene(
                "paper",
                dither(
                    Field::Linear { angle: 60.0 },
                    Matrix::Bayer8,
                    3,
                    &[Rgba8::rgb(0xf4f1ea), Rgba8::rgb(0xcfd8dc)],
                ),
                0.08,
                0.018,
                0.35,
            ),
        },
        ScenePreset {
            id: "signal",
            name: "Signal",
            tagline: "A single halo that pulls the eye to the centre.",
            scene: scene(
                "signal",
                dither(
                    Field::Radial {
                        cx: 0.5,
                        cy: 0.55,
                        radius: 0.85,
                        falloff: 1.4,
                    },
                    Matrix::Noise,
                    3,
                    &[ABYSS, Rgba8::rgb(0x1b4b66), ICE],
                ),
                0.11,
                0.022,
                0.8,
            ),
        },
        ScenePreset {
            id: "bare",
            name: "Bare",
            tagline: "No frame, no padding: just the recording.",
            scene: scene(
                "bare",
                Background::Solid {
                    color: Rgba8::rgb(0x000000),
                },
                0.0,
                0.0,
                0.0,
            ),
        },
    ]
}

/// Looks a preset up by its id.
pub fn preset(id: &str) -> Option<ScenePreset> {
    presets().into_iter().find(|preset| preset.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preset_ids_are_unique_and_self_describing() {
        let presets = presets();
        for (index, preset) in presets.iter().enumerate() {
            assert_eq!(preset.scene.preset.as_deref(), Some(preset.id));
            assert!(
                presets[index + 1..]
                    .iter()
                    .all(|other| other.id != preset.id)
            );
            assert!(preset.scene.padding <= Scene::MAX_PADDING);
            assert!(preset.scene.corner_radius <= Scene::MAX_CORNER_RADIUS);
        }
    }

    #[test]
    fn new_takes_are_full_bleed_without_retiring_pack_ice() {
        let default = Scene::default();
        assert!(default.preset.is_none());
        assert!(matches!(default.background, Background::Solid { .. }));
        assert_eq!(
            (default.padding, default.corner_radius, default.shadow),
            (0., 0., 0.)
        );
        assert!(matches!(
            preset("pack-ice").unwrap().scene.background,
            Background::Dither(_)
        ));
    }

    #[test]
    fn scenes_round_trip_through_json() {
        for preset in presets() {
            let json = serde_json::to_string(&preset.scene).unwrap();
            assert_eq!(
                serde_json::from_str::<Scene>(&json).unwrap(),
                preset.scene,
                "{}",
                preset.id
            );
        }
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
