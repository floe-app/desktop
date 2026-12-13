//! A row of choices of which exactly one is in use, such as the inspector's pages.
use crate::{design::*, ui::*};
use gpui::{prelude::*, *};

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
/// choosing never shifts the row.
pub fn segment(
    id: impl Into<ElementId>,
    name: impl Into<SharedString>,
    selected: bool,
) -> Stateful<Div> {
    let name = name.into();
    div()
        .id(id)
        .role(Role::RadioButton)
        .aria_label(name.clone())
        .aria_toggled(selected.into())
        .flex_1()
        .min_w_0()
        .h(px(size::SEGMENT))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::CONTROL - space::XXS))
        .cursor_pointer()
        .map(|el| {
            if selected {
                el.bg(Tone::Raised).child(text(name, Tone::Text))
            } else {
                el.hover(|style| style.bg(Tone::Hover))
                    .child(text(name, Tone::TextMuted))
            }
        })
}
