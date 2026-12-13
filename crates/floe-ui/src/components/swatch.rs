//! A background choice in the inspector.
use super::{ClickHandler, focus_handle, keep_focus, shows_focus};
use crate::{design::*, ui::tooltip};
use gpui::{base, component::ThemeStyled as _, prelude::*, *};

/// A filled square, named by its tooltip. The one in use carries an accent ring; the
/// ring's room is reserved in every state so choosing never shifts the row. Keyboard
/// focus adds Kit's wider ring outside it.
#[derive(IntoElement)]
pub struct Swatch {
    id: ElementId,
    name: &'static str,
    fill: Fill,
    selected: bool,
    disabled: bool,
    on_click: Option<ClickHandler>,
}

impl Swatch {
    pub fn new(
        id: impl Into<ElementId>,
        name: &'static str,
        fill: impl Into<Fill>,
        selected: bool,
    ) -> Self {
        Self {
            id: id.into(),
            name,
            fill: fill.into(),
            selected,
            disabled: false,
            on_click: None,
        }
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }
}

impl RenderOnce for Swatch {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (selected, live) = (self.selected, !self.disabled);
        let focus = focus_handle(&self.id, None, window, cx);
        let ring = shows_focus(&focus, window);
        let edge = if selected {
            Tone::Accent.hsla()
        } else {
            transparent_black()
        };
        base::Button::new(self.id)
            .track_focus(&focus)
            .disabled(self.disabled)
            .role(Role::RadioButton)
            .aria_toggled(selected.into())
            .accessibility_label(self.name)
            .flex_none()
            .size(px(size::SWATCH))
            .p(px(space::XXS))
            .rounded(px(radius::CONTROL + space::XXS))
            .border_1()
            .when(live && !selected, |el| {
                el.hover(|s| s.border_color(Tone::BorderStrong))
            })
            .when(live, |el| el.cursor_pointer().on_any_mouse_down(keep_focus))
            // Kit's ring tints the edge too; the edge is put back after it, so focus
            // never reads as the swatch in use.
            .when(ring, |el| el.focus_ring_style(window, cx))
            .border_color(edge)
            .child(
                div()
                    .size_full()
                    .rounded(px(radius::CONTROL))
                    .border_1()
                    .border_color(Tone::Border)
                    .bg(self.fill),
            )
            .when_some(self.on_click, |el, handler| {
                el.on_click(move |e, w, cx| handler(e, w, cx))
            })
            .tooltip(tooltip(self.name, None))
    }
}
