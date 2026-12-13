//! A row of choices of which exactly one is in use, such as an export's format.
use super::keep_focus;
use crate::{design::*, ui::*};
use gpui::{base, prelude::*, *};

/// The sunken track that holds the choices of one control, named `label` for
/// assistive technology.
pub fn segmented(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    row()
        .id(id)
        .role(Role::RadioGroup)
        .aria_label(label)
        .w_full()
        .p(px(space::XXS))
        .gap(px(space::XXS))
        .rounded(px(radius::CONTROL))
        .bg(Tone::Canvas)
}

/// One choice in a segmented track. The one in use is raised; the others are quiet
/// text that lights up under the pointer. Every choice has the same width, so
/// choosing never shifts the row. Each is a tab stop; keyboard focus colours its
/// edge, which is reserved in every state, inside the track.
pub fn segment(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    selected: bool,
) -> base::Button {
    let name = name.into();
    base::Button::new(id)
        .role(Role::RadioButton)
        .aria_toggled(selected.into())
        .accessibility_label(name.clone())
        .flex_1()
        .min_w_0()
        .h(px(size::SEGMENT))
        .rounded(px(radius::CONTROL - space::XXS))
        .border_1()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(Tone::Accent))
        .cursor_pointer()
        .on_any_mouse_down(keep_focus)
        .map(|el| {
            if selected {
                el.bg(Tone::Raised).child(text(name, Tone::Text))
            } else {
                el.hover(|style| style.bg(Tone::Hover))
                    .child(text(name, Tone::TextMuted))
            }
        })
}
