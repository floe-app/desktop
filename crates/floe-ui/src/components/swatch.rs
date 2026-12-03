//! A background choice in the inspector.
use crate::design::*;
use gpui::{component::tooltip::Tooltip, prelude::*, *};

/// A filled square, named by its tooltip. The one in use carries an accent ring; the
/// ring's room is reserved in every state so choosing never shifts the row.
pub fn swatch(
    id: impl Into<ElementId>,
    name: &'static str,
    fill: impl Into<Fill>,
    selected: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .role(Role::RadioButton)
        .aria_label(name)
        .aria_toggled(selected.into())
        .flex_none()
        .size(px(size::SWATCH))
        .p(px(space::XXS))
        .rounded(px(radius::CONTROL + space::XXS))
        .border_1()
        .border_color(if selected {
            Tone::Accent.hsla()
        } else {
            transparent_black()
        })
        .when(!selected, |el| {
            el.hover(|s| s.border_color(Tone::BorderStrong))
        })
        .cursor_pointer()
        .child(
            div()
                .size_full()
                .rounded(px(radius::CONTROL))
                .border_1()
                .border_color(Tone::Border)
                .bg(fill),
        )
        .tooltip(move |w, cx| Tooltip::new(name).build(w, cx))
}
