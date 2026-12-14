//! Interactive 16:9 aim pad for positioning a manual (`ZoomFocus::Fixed`) zoom target.
use crate::{design::*, ui::*};
use floe_core::Vec2;
use gpui::{prelude::*, *};
use std::{cell::RefCell, rc::Rc};

/// Callback fired with the normalised `(0..=1, 0..=1)` target point when the user
/// clicks or drags inside the pad.
type PickHandler = Rc<dyn Fn(Vec2, bool, &mut Window, &mut App)>;

/// A compact 16:9 surface preview showing the current zoom target crosshair. Clicking
/// or dragging anywhere inside moves the camera target to that normalised point.
#[derive(IntoElement)]
pub struct TargetPad {
    id: ElementId,
    point: Vec2,
    disabled: bool,
    on_pick: Option<PickHandler>,
}

impl TargetPad {
    pub fn new(id: impl Into<ElementId>, point: Vec2) -> Self {
        Self {
            id: id.into(),
            point: Vec2::new(point.x.clamp(0.0, 1.0), point.y.clamp(0.0, 1.0)),
            disabled: false,
            on_pick: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Runs on press, drag (`commit = false`) and release (`commit = true`).
    pub fn on_pick(
        mut self,
        handler: impl Fn(Vec2, bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_pick = Some(Rc::new(handler));
        self
    }
}

/// Maps window pointer coordinates inside `bounds` to a normalised `0..=1` surface point.
fn map_point(pos: Point<Pixels>, bounds: Bounds<Pixels>) -> Vec2 {
    let w: f32 = bounds.size.width.into();
    let h: f32 = bounds.size.height.into();
    if w <= 0.0 || h <= 0.0 {
        return Vec2::CENTER;
    }
    let x: f32 = (pos.x - bounds.origin.x).into();
    let y: f32 = (pos.y - bounds.origin.y).into();
    Vec2::new((x / w).clamp(0.0, 1.0), (y / h).clamp(0.0, 1.0))
}

impl RenderOnce for TargetPad {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let bounds_state = window.use_keyed_state((self.id.clone(), "bounds"), cx, |_, _| {
            Rc::new(RefCell::new(None::<Bounds<Pixels>>))
        });
        let dragging_state = window.use_keyed_state((self.id.clone(), "drag"), cx, |_, _| {
            Rc::new(RefCell::new(false))
        });
        let bounds_ref = bounds_state.read(cx).clone();
        let dragging_ref = dragging_state.read(cx).clone();
        if self.disabled {
            *dragging_ref.borrow_mut() = false;
        }

        let probe_bounds = bounds_ref.clone();
        let probe = gpui::canvas(
            move |bounds, _, _| {
                *probe_bounds.borrow_mut() = Some(bounds);
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();

        let readout = format!(
            "{}% \u{00b7} {}%",
            (self.point.x * 100.0).round() as i32,
            (self.point.y * 100.0).round() as i32
        );

        let live = !self.disabled;
        let on_pick = self.on_pick;

        let pad = div()
            .id(self.id)
            .role(Role::Slider)
            .aria_label(format!("Zoom target {readout}"))
            .relative()
            .w_full()
            .h(px(size::TARGET_PAD_H))
            .rounded(px(radius::CONTROL))
            .overflow_hidden()
            .bg(Tone::Canvas)
            .border_1()
            .border_color(Tone::BorderStrong)
            .when(live, |el| {
                el.cursor(CursorStyle::Crosshair)
                    .hover(|s| s.border_color(Tone::Accent))
            })
            .child(probe)
            // Subtle rule-of-halves crosshair guides.
            .child(
                div()
                    .absolute()
                    .top(relative(0.5))
                    .left_0()
                    .right_0()
                    .h(px(size::HAIRLINE))
                    .bg(Tone::Border),
            )
            .child(
                div()
                    .absolute()
                    .left(relative(0.5))
                    .top_0()
                    .bottom_0()
                    .w(px(size::HAIRLINE))
                    .bg(Tone::Border),
            )
            // Target indicator dot.
            .child(
                div()
                    .absolute()
                    .left(relative(self.point.x))
                    .top(relative(self.point.y))
                    .ml(px(-size::DOT / 2. - space::XXS))
                    .mt(px(-size::DOT / 2. - space::XXS))
                    .size(px(size::DOT + 2. * space::XXS))
                    .rounded_full()
                    .bg(Tone::Accent)
                    .border_2()
                    .border_color(Tone::Canvas),
            )
            .when_some(live.then_some(on_pick).flatten(), |el, handler| {
                let down_bounds = bounds_ref.clone();
                let down_drag = dragging_ref.clone();
                let down_cb = handler.clone();

                let move_bounds = bounds_ref.clone();
                let move_drag = dragging_ref.clone();
                let move_cb = handler.clone();

                let up_bounds = bounds_ref.clone();
                let up_drag = dragging_ref.clone();
                let up_cb = handler.clone();

                let up_out_bounds = bounds_ref;
                let up_out_drag = dragging_ref;
                let up_out_cb = handler;

                el.on_mouse_down(MouseButton::Left, move |e, w, cx| {
                    w.prevent_default();
                    *down_drag.borrow_mut() = true;
                    if let Some(bounds) = *down_bounds.borrow() {
                        down_cb(map_point(e.position, bounds), false, w, cx);
                    }
                })
                .on_mouse_move(move |e, w, cx| {
                    if *move_drag.borrow()
                        && let Some(bounds) = *move_bounds.borrow()
                    {
                        move_cb(map_point(e.position, bounds), false, w, cx);
                    }
                })
                .on_mouse_up(MouseButton::Left, move |e, w, cx| {
                    if std::mem::replace(&mut *up_drag.borrow_mut(), false)
                        && let Some(bounds) = *up_bounds.borrow()
                    {
                        up_cb(map_point(e.position, bounds), true, w, cx);
                    }
                })
                .on_mouse_up_out(MouseButton::Left, move |e, w, cx| {
                    if std::mem::replace(&mut *up_out_drag.borrow_mut(), false)
                        && let Some(bounds) = *up_out_bounds.borrow()
                    {
                        up_out_cb(map_point(e.position, bounds), true, w, cx);
                    }
                })
            });

        col()
            .w_full()
            .gap(px(space::XS))
            .when(self.disabled, |el| el.opacity(opacity::DISABLED))
            .child(
                row()
                    .w_full()
                    .justify_between()
                    .child(small("Target point", Tone::TextMuted))
                    .child(mono(readout, font::SMALL, Tone::TextMuted)),
            )
            .child(pad)
    }
}

#[cfg(test)]
mod tests {
    use super::map_point;
    use floe_core::Vec2;
    use gpui::{Bounds, point, px, size};

    #[test]
    fn map_point_normalises_and_clamps_to_unit_square() {
        let bounds = Bounds::new(point(px(100.), px(50.)), size(px(200.), px(100.)));
        assert_eq!(map_point(point(px(200.), px(100.)), bounds), Vec2::CENTER);
        assert_eq!(
            map_point(point(px(50.), px(200.)), bounds),
            Vec2::new(0.0, 1.0)
        );
        assert_eq!(
            map_point(point(px(350.), px(10.)), bounds),
            Vec2::new(1.0, 0.0)
        );
    }
}
