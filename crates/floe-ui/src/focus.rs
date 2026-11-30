//! GPUI moves keyboard focus between elements but does not scroll an enclosing
//! scrollable element. Reveal a keyboard-focused control by the smallest necessary
//! distance. Mouse scrolling is never pulled back to the focused control.
use crate::design::space;
use gpui::{prelude::*, *};

#[derive(IntoElement)]
pub(super) struct Reveal {
    control: AnyElement,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

/// Wraps `control`, whose element tracks `focus`, inside the area `scroll` moves.
pub(super) fn reveal(
    scroll: &ScrollHandle,
    focus: &FocusHandle,
    control: impl IntoElement,
) -> Reveal {
    Reveal {
        control: control.into_any_element(),
        focus: focus.clone(),
        scroll: scroll.clone(),
    }
}

impl RenderOnce for Reveal {
    fn render(self, w: &mut Window, _: &mut App) -> impl IntoElement {
        let reveal = w.last_input_was_keyboard() && self.focus.is_focused(w);
        let scroll = self.scroll;
        div().child(self.control).when(reveal, |el| {
            el.on_children_prepainted(move |children, w, _| {
                let Some(control) = children.first() else {
                    return;
                };
                let view = scroll.bounds();
                let inset = px(space::XS);
                let delta = if control.top() < view.top() + inset {
                    view.top() + inset - control.top()
                } else if control.bottom() > view.bottom() - inset {
                    view.bottom() - inset - control.bottom()
                } else {
                    return;
                };
                let mut dest = scroll.offset();
                let y = (dest.y + delta).clamp(-scroll.max_offset().y, Pixels::ZERO);
                if dest.y != y {
                    dest.y = y;
                    scroll.set_offset(dest);
                    w.on_next_frame(|w, _| w.refresh())
                }
            })
        })
    }
}
