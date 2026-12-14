//! Layout of the inspector: titled sections, hairlines between them and the rows
//! inside them.
use crate::{design::*, ui::*};
use gpui::{prelude::*, *};

/// One group of the inspector: a quiet title tightly paired with its controls.
pub fn section(title: &'static str) -> Div {
    col()
        .w_full()
        .gap(px(space::S))
        .child(small(title, Tone::TextMuted).font_weight(FontWeight::MEDIUM))
}

/// A hairline rule separating consecutive sections inside an inspector page.
pub fn divider() -> Div {
    div()
        .w_full()
        .h(px(size::HAIRLINE))
        .flex_none()
        .bg(Tone::Border)
}
