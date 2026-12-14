//! An on and off setting, such as Show clicks.
use super::{focus_handle, keep_focus, shows_focus};
use crate::{design::*, ui::*};
use gpui::{base, component::ThemeStyled as _, prelude::*, *};

/// Lets the track follow the pointer anywhere over its switch, name included.
const GROUP: &str = "switch";

/// Critically damped spring for the switch thumb (2 * sqrt(800) ≈ 56.57).
const THUMB_SPRING: SpringConfig = SpringConfig::new(800., 56.57, 1.);

type ChangeHandler = Box<dyn Fn(&bool, &mut Window, &mut App)>;

/// A pill track with a round thumb: on the left on a raised track when off, on the
/// right on the accent when on. The thumb's position and its contrast with the track
/// show the state; colour alone never does.
#[derive(IntoElement)]
pub struct Switch {
    id: ElementId,
    name: SharedString,
    checked: bool,
    labelled: bool,
    disabled: bool,
    on_change: Option<ChangeHandler>,
}

impl Switch {
    /// A switch named `name` for assistive technology, showing `checked`.
    pub fn new(id: impl Into<ElementId>, name: impl Into<SharedString>, checked: bool) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            checked,
            labelled: false,
            disabled: false,
            on_change: None,
        }
    }

    /// Shows the name on the left of the track, across the row. The whole row turns
    /// the switch.
    pub fn labelled(mut self) -> Self {
        self.labelled = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Runs with the new state when the switch is turned.
    pub fn on_change(mut self, handler: impl Fn(&bool, &mut Window, &mut App) + 'static) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Switch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (checked, live) = (self.checked, !self.disabled);
        let focus = focus_handle(&self.id, None, window, cx);
        let ring = shows_focus(&focus, window);
        // The track's fill and edge, at rest and under the pointer, and the thumb.
        let (fill, fill_hover, edge, edge_hover, thumb) = if checked {
            let (rest, hover) = (Tone::Accent, Tone::AccentHover);
            (rest, hover, rest, hover, Tone::OnAccent)
        } else {
            let edge = Tone::BorderStrong;
            (Tone::Raised, Tone::RaisedHover, edge, edge, Tone::TextMuted)
        };
        let thumb_target = if checked { size::THUMB } else { 0. };
        let track = div()
            .flex_none()
            .flex()
            .items_center()
            .w(px(size::SWITCH_W))
            .h(px(size::SWITCH_H))
            // The edge and the padding together leave the thumb its 2 px all round.
            .p(px(space::XXS - size::HAIRLINE))
            .rounded(px(size::SWITCH_H / 2.))
            .border_1()
            .border_color(edge)
            .bg(fill)
            .when(live, |t| {
                t.group_hover(GROUP, |s| s.bg(fill_hover).border_color(edge_hover))
            })
            .when(ring, |t| t.focus_ring_style(window, cx))
            .child(
                div()
                    .flex_none()
                    .size(px(size::THUMB))
                    .rounded_full()
                    .bg(thumb)
                    .with_spring(
                        (self.id.clone(), "thumb"),
                        SpringAnimation::new(THUMB_SPRING)
                            .to(thumb_target)
                            .with_epsilon(0.25),
                        |el, x| el.ml(px(x.clamp(0., size::THUMB))),
                    ),
            );
        base::Switch::new(self.id)
            .checked(checked)
            .disabled(self.disabled)
            .track_focus(&focus)
            .accessibility_label(self.name.clone())
            .group(GROUP)
            .flex()
            .items_center()
            .when(live, |s| s.cursor_pointer().on_any_mouse_down(keep_focus))
            .when(self.disabled, |s| s.opacity(opacity::DISABLED))
            .map(|s| {
                if self.labelled {
                    s.w_full()
                        .gap(px(space::M))
                        .justify_between()
                        .child(text(self.name, Tone::Text).min_w_0())
                        .child(track)
                } else {
                    s.flex_none().child(track)
                }
            })
            .when_some(self.on_change, |s, handler| {
                s.on_change(move |on, _, w, cx| handler(&on, w, cx))
            })
    }
}
