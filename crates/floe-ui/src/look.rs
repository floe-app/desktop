//! The look of a take as the inspector edits it: the dials and their ranges in the
//! units people read, and the background presets.
use floe_core::{Background, Scene, dither::Rgba8};
use gpui::{
    App, AppContext as _, Entity, Window, component::slider::SliderState, linear_color_stop,
    linear_gradient, rgb, solid_background,
};

/// A value of the look that a slider sets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Dial {
    Padding,
    Corners,
    Shadow,
    Cursor,
    Zoom,
}

impl Dial {
    pub const ALL: [Dial; 5] = [
        Dial::Padding,
        Dial::Corners,
        Dial::Shadow,
        Dial::Cursor,
        Dial::Zoom,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Dial::Padding => "Padding",
            Dial::Corners => "Corners",
            Dial::Shadow => "Shadow",
            Dial::Cursor => "Cursor size",
            Dial::Zoom => "Zoom depth",
        }
    }

    /// `(min, max, step)` in the units the label shows. Framing reads as a share of
    /// what the scene allows; cursor size and zoom read as a multiple.
    fn range(self) -> (f32, f32, f32) {
        match self {
            Dial::Padding | Dial::Corners | Dial::Shadow => (0., 100., 1.),
            Dial::Cursor => (1., 3., 0.1),
            Dial::Zoom => (1.25, 3., 0.25),
        }
    }

    /// The dial's value in `scene`, in slider units.
    pub fn get(self, scene: &Scene) -> f32 {
        let (min, max, _) = self.range();
        let value = match self {
            Dial::Padding => scene.padding / Scene::MAX_PADDING * 100.,
            Dial::Corners => scene.corner_radius / Scene::MAX_CORNER_RADIUS * 100.,
            Dial::Shadow => scene.shadow * 100.,
            Dial::Cursor => scene.cursor.size,
            Dial::Zoom => scene.zoom.scale,
        };
        value.clamp(min, max)
    }

    /// Write a slider value into `scene`.
    pub fn set(self, scene: &mut Scene, value: f32) {
        let (min, max, _) = self.range();
        let value = value.clamp(min, max);
        match self {
            Dial::Padding => scene.padding = value / 100. * Scene::MAX_PADDING,
            Dial::Corners => scene.corner_radius = value / 100. * Scene::MAX_CORNER_RADIUS,
            Dial::Shadow => scene.shadow = value / 100.,
            Dial::Cursor => scene.cursor.size = value,
            Dial::Zoom => scene.zoom.scale = value,
        }
    }

    pub fn label(self, value: f32) -> String {
        match self {
            Dial::Padding | Dial::Corners | Dial::Shadow => format!("{}%", value.round() as i32),
            Dial::Cursor | Dial::Zoom => format!("{}×", trimmed(value)),
        }
    }

    fn slider(self, scene: &Scene) -> SliderState {
        let (min, max, step) = self.range();
        SliderState::new()
            .min(min)
            .max(max)
            .step(step)
            .default_value(self.get(scene))
    }
}

/// `1.5`, `2`, `1.25`: two decimals at most, no trailing zeros.
fn trimmed(value: f32) -> String {
    let text = format!("{value:.2}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The slider state of every dial.
pub(super) struct Look([Entity<SliderState>; 5]);

impl Look {
    pub fn new(scene: &Scene, cx: &mut App) -> Self {
        Self(Dial::ALL.map(|dial| cx.new(|_| dial.slider(scene))))
    }

    pub fn state(&self, dial: Dial) -> &Entity<SliderState> {
        &self.0[dial as usize]
    }

    /// Move every slider to `scene`, for a newly selected take or a preset that changed
    /// several values at once. Setting a value emits no slider event.
    pub fn sync(&self, scene: &Scene, w: &mut Window, cx: &mut App) {
        for dial in Dial::ALL {
            let value = dial.get(scene);
            self.state(dial)
                .update(cx, |state, cx| state.set_value(value, w, cx));
        }
    }
}

/// A background preset. Gradients run corner to corner, top left to bottom right.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Backdrop {
    Solid(&'static str, u32),
    Gradient(&'static str, u32, u32),
}

/// The scene's angle for a top-left to bottom-right gradient: 0° runs left to right and
/// the angle turns clockwise, because the scene's y axis points down.
const DIAGONAL: f32 = 45.;

/// Black first: it is the backdrop of a new take.
pub(super) const BACKDROPS: [Backdrop; 9] = [
    Backdrop::Solid("Black", 0x000000),
    Backdrop::Solid("Graphite", 0x2b2d31),
    Backdrop::Solid("Paper", 0xeceef2),
    Backdrop::Gradient("Lagoon", 0x4fd1c5, 0x3b5bdb),
    Backdrop::Gradient("Dusk", 0xff7a59, 0x8e3a9d),
    Backdrop::Gradient("Grape", 0x8e2de2, 0x4a00e0),
    Backdrop::Gradient("Peach", 0xffc49b, 0xe0607e),
    Backdrop::Gradient("Forest", 0x134e5e, 0x71b280),
    Backdrop::Gradient("Night", 0x0f2027, 0x2c5364),
];

impl Backdrop {
    pub fn name(self) -> &'static str {
        match self {
            Backdrop::Solid(name, _) | Backdrop::Gradient(name, _, _) => name,
        }
    }

    pub fn background(self) -> Background {
        match self {
            Backdrop::Solid(_, color) => Background::Solid {
                color: Rgba8::rgb(color),
            },
            Backdrop::Gradient(_, from, to) => Background::Gradient {
                from: Rgba8::rgb(from),
                to: Rgba8::rgb(to),
                angle: DIAGONAL,
            },
        }
    }

    /// The same backdrop painted on a swatch. GPUI measures angles from the top,
    /// clockwise, so the scene's diagonal is a quarter turn further on.
    pub fn fill(self) -> gpui::Background {
        match self {
            Backdrop::Solid(_, color) => solid_background(rgb(color)),
            Backdrop::Gradient(_, from, to) => linear_gradient(
                DIAGONAL + 90.,
                linear_color_stop(rgb(from), 0.),
                linear_color_stop(rgb(to), 1.),
            ),
        }
    }

    /// The new-take default, which leaves nothing visible around the recording.
    pub fn is_bare(self) -> bool {
        self.background() == Scene::default().background
    }
}

/// A scene's background painted by GPUI, as the export composes it: for the frame's
/// placeholder while the still is read. `None` for backgrounds GPUI cannot paint.
pub(super) fn fill_of(background: &Background) -> Option<gpui::Background> {
    let hex = |c: Rgba8| (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b);
    match *background {
        Background::Solid { color } => Some(solid_background(rgb(hex(color)))),
        Background::Gradient { from, to, angle } => Some(linear_gradient(
            angle + 90.,
            linear_color_stop(rgb(hex(from)), 0.),
            linear_color_stop(rgb(hex(to)), 1.),
        )),
        _ => None,
    }
}

/// The framing a first backdrop brings, so the backdrop shows at once. These are the
/// values of the alpha's Pack Ice look.
pub(super) fn frame_up(scene: &mut Scene) {
    scene.padding = 0.09;
    scene.corner_radius = 0.022;
    scene.shadow = 0.7;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_dial_reads_back_what_it_wrote() {
        for dial in Dial::ALL {
            let (min, max, step) = dial.range();
            let mut scene = Scene::default();
            let mut value = min;
            while value <= max {
                dial.set(&mut scene, value);
                assert!(
                    (dial.get(&scene) - value).abs() < step / 2.,
                    "{dial:?} at {value}"
                );
                value += step;
            }
            dial.set(&mut scene, max * 10.);
            assert_eq!(dial.get(&scene), max, "{dial:?} past its end");
        }
    }

    #[test]
    fn framing_stays_inside_what_the_scene_allows() {
        let mut scene = Scene::default();
        for dial in [Dial::Padding, Dial::Corners, Dial::Shadow] {
            dial.set(&mut scene, 100.);
        }
        assert!(scene.padding <= Scene::MAX_PADDING);
        assert!(scene.corner_radius <= Scene::MAX_CORNER_RADIUS);
        assert!(scene.shadow <= 1.);
    }

    #[test]
    fn labels_read_like_the_value() {
        assert_eq!(Dial::Padding.label(0.), "0%");
        assert_eq!(Dial::Shadow.label(69.6), "70%");
        assert_eq!(Dial::Cursor.label(1.5), "1.5×");
        assert_eq!(Dial::Zoom.label(2.), "2×");
        assert_eq!(Dial::Zoom.label(1.25), "1.25×");
    }

    #[test]
    fn a_new_take_starts_on_the_first_backdrop_and_the_others_frame_it() {
        assert_eq!(BACKDROPS[0].background(), Scene::default().background);
        assert!(BACKDROPS[0].is_bare());
        for (i, b) in BACKDROPS.iter().enumerate().skip(1) {
            assert!(!b.is_bare(), "{}", b.name());
            assert!(
                BACKDROPS[..i]
                    .iter()
                    .all(|other| other.background() != b.background())
            );
        }
        let mut scene = Scene::default();
        frame_up(&mut scene);
        for dial in [Dial::Padding, Dial::Corners, Dial::Shadow] {
            assert!(dial.get(&scene) > 0. && dial.get(&scene) < 100.);
        }
    }
}
