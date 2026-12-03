//! Layout of the inspector: titled sections and the rows inside them.
use crate::{design::*, ui::*};
use gpui::{prelude::*, *};

/// One group of the inspector: a quiet title over its controls.
pub fn section(title: &'static str) -> Div {
    col()
        .w_full()
        .gap(px(space::M))
        .child(small(title, Tone::TextMuted).font_weight(FontWeight::MEDIUM))
}

/// A named slider with its current value at the end of the name, so the number is
/// read without hovering the thumb.
pub fn slider_row(name: &'static str, value: String, slider: impl IntoElement) -> Div {
    col()
        .w_full()
        .gap(px(space::XS))
        .child(
            row()
                .w_full()
                .justify_between()
                .child(text(name, Tone::Text))
                .child(mono(value, font::SMALL, Tone::TextMuted)),
        )
        .child(slider)
}
