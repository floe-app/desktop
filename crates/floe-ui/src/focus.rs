//! GPUI moves keyboard focus between divs, but does not scroll an enclosing
//! scrollable div. Reveal only a keyboard-focused control, by the smallest
//! necessary distance. Mouse scrolling is never pulled back to the selection.
use super::*;

#[derive(IntoElement)]
pub(super) struct DeskControl {
    inner: Stateful<Div>,
    scroll: ScrollHandle,
}
impl Studio {
    pub(super) fn desk_control(&self, inner: Stateful<Div>) -> DeskControl {
        DeskControl {
            inner,
            scroll: self.scroll.clone(),
        }
    }
}
impl RenderOnce for DeskControl {
    fn render(self, w: &mut Window, cx: &mut App) -> impl IntoElement {
        let key = Element::id(&self.inner).expect("focusable control ID");
        let handle = w.use_keyed_state(key, cx, |_, cx| cx.focus_handle().tab_stop(true));
        let handle = handle.read(cx);
        let reveal = w.last_input_was_keyboard() && handle.is_focused(w);
        let wrapper = div().child(self.inner.track_focus(handle));
        wrapper.when(reveal, |el| {
            el.on_children_prepainted(move |children, w, _| {
                let Some(control) = children.first() else {
                    return;
                };
                let view = self.scroll.bounds();
                let inset = px(4.);
                let delta = if control.top() < view.top() + inset {
                    view.top() + inset - control.top()
                } else if control.bottom() > view.bottom() - inset {
                    view.bottom() - inset - control.bottom()
                } else {
                    return;
                };
                let mut dest = self.scroll.offset();
                let y = (dest.y + delta).clamp(-self.scroll.max_offset().y, px(0.));
                if dest.y != y {
                    dest.y = y;
                    self.scroll.set_offset(dest);
                    w.on_next_frame(|w, _| w.refresh())
                }
            })
        })
    }
}
