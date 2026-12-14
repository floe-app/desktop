//! Shared building blocks. Views compose these instead of styling text, rows and
//! shortcut hints inline, so every size and colour comes from `design.rs`.
use crate::design::*;
use gpui::{
    component::{kbd::Kbd, tooltip::Tooltip},
    prelude::*,
    *,
};

pub fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub fn col() -> Div {
    div().flex().flex_col()
}

fn styled_text(value: impl Into<SharedString>, size: f32, tone: Tone) -> Div {
    div()
        .text_size(px(size))
        .line_height(px((size * font::LEADING).round()))
        .text_color(tone)
        .child(value.into())
}
/// Body text.
pub fn text(value: impl Into<SharedString>, tone: Tone) -> Div {
    styled_text(value, font::BODY, tone)
}
/// Body text at medium weight, for setting names.
pub fn strong(value: impl Into<SharedString>) -> Div {
    text(value, Tone::Text).font_weight(FontWeight::MEDIUM)
}
/// Notes and the take list heading.
pub fn small(value: impl Into<SharedString>, tone: Tone) -> Div {
    styled_text(value, font::SMALL, tone)
}
/// Figures that must not jitter as they change, and file paths.
pub fn mono(value: impl Into<SharedString>, size: f32, tone: Tone) -> Div {
    styled_text(value, size, tone).font_family(mono_font())
}

/// A raised panel on the window's ground: the take list and the inspector. Its
/// hairline edge, not a shadow, separates it from the window.
pub fn panel() -> Div {
    col()
        .bg(Tone::Surface)
        .rounded(px(radius::PANEL))
        .border_1()
        .border_color(Tone::Border)
}

/// Pinned header shared by both side panels so their titles and hairlines sit on
/// one horizontal line across the studio, aligned with the top rail icon.
pub fn panel_header(title: &'static str) -> Div {
    row()
        .w_full()
        .h(px(size::TOP_BAR))
        .flex_none()
        .px(px(space::L))
        .justify_between()
        .gap(px(space::S))
        .border_b_1()
        .border_color(Tone::Border)
        .child(strong(title))
}

/// The red mark beside the elapsed time of a live recording.
pub fn record_mark() -> Div {
    div()
        .size(px(size::DOT))
        .rounded_full()
        .bg(Tone::Record)
        .flex_none()
}

fn keycap(keys: &'static str) -> Option<Kbd> {
    Keystroke::parse(keys).ok().map(Kbd::new)
}

/// "Press [key] to …", the hint an empty frame shows.
pub fn key_hint(keys: &'static str, action: &'static str) -> Div {
    row()
        .gap(px(space::XS))
        .child(text("Press", Tone::TextMuted))
        .children(keycap(keys))
        .child(text(action, Tone::TextMuted))
}

/// A tooltip that names a control's action and shows its shortcut, when it has one.
/// The studio's own controls take it through their `tooltip` or `keys`.
pub fn tooltip(
    tip: impl Into<SharedString>,
    keys: Option<&'static str>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    let tip = tip.into();
    move |w, cx| {
        Tooltip::new(tip.clone())
            .key_binding(keys.and_then(keycap))
            .build(w, cx)
    }
}

/// One entry of the take list. Selection is a fill; keyboard focus adds an accent
/// edge, which is reserved in every state so focus never shifts the text.
pub fn list_row(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    row()
        .id(id)
        .w_full()
        .h(px(size::ROW))
        .flex_none()
        .px(px(space::S))
        .gap(px(space::M))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(transparent_black())
        .when(selected, |el| el.bg(Tone::Selected))
}

/// A setting: its name and an optional note on the left, the control on the right.
pub fn setting_row(
    name: &'static str,
    note: Option<&'static str>,
    control: impl IntoElement,
) -> Div {
    row()
        .w_full()
        .gap(px(space::L))
        .justify_between()
        .child(
            col()
                .min_w_0()
                .flex_1()
                .gap(px(space::XXS))
                .child(strong(name))
                .children(note.map(|n| small(n, Tone::TextMuted))),
        )
        .child(
            div()
                .w(px(size::SETTING_CONTROL))
                .flex_none()
                .child(control),
        )
}
/// A switch aligned to the end of the setting's control column.
pub fn end(control: impl IntoElement) -> Div {
    row().justify_end().child(control)
}
