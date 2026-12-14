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
