//! A square button that shows only an icon, such as Play or Settings.
use super::{ClickHandler, focus_handle, glyph, keep_focus, shows_focus};
use crate::{design::*, ui::tooltip};
use gpui::{assets::IconName, base, component::ThemeStyled as _, prelude::*, *};

/// Lets the icon follow the pointer over its button.
const GROUP: &str = "icon-button";

/// An icon on no fill. The icon is muted at rest and brightens under the pointer, over
/// a quiet fill. With no text to read, its name is always in a tooltip, with the
/// shortcut when it has one, and is what assistive technology reads.
#[derive(IntoElement)]
pub struct IconButton {
    id: ElementId,
    icon: IconName,
    label: SharedString,
    keys: Option<&'static str>,
    small: bool,
    disabled: bool,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
}

impl IconButton {
    pub fn new(id: impl Into<ElementId>, icon: IconName, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            icon,
            label: label.into(),
            keys: None,
            small: false,
            disabled: false,
            focus: None,
            on_click: None,
        }
    }

    /// The shortcut that does the same, shown in the tooltip.
    pub fn keys(mut self, keys: &'static str) -> Self {
        self.keys = Some(keys);
        self
    }

    /// The small size, for a control inside something small, such as a toast.
    pub fn small(mut self) -> Self {
        self.small = true;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Uses a focus handle the caller owns, to move focus to the button.
    pub fn track_focus(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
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

impl RenderOnce for IconButton {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (side, icon) = if self.small {
            (size::CONTROL_SMALL, size::ICON_SMALL)
        } else {
            (size::CONTROL, size::ICON)
        };
        let focus = focus_handle(&self.id, self.focus, window, cx);
        let ring = shows_focus(&focus, window);
        let live = !self.disabled;
        base::Button::new(self.id)
            .track_focus(&focus)
            .disabled(self.disabled)
            .accessibility_label(self.label.clone())
            .group(GROUP)
            .flex_none()
            .size(px(side))
            .rounded(px(radius::CONTROL))
            .hover(|s| s.bg(Tone::Hover))
            .active(|s| s.bg(Tone::Raised))
            .when(live, |b| b.cursor_pointer().on_any_mouse_down(keep_focus))
            .when(self.disabled, |b| b.opacity(opacity::DISABLED))
            .when(ring, |b| b.focus_ring_style(window, cx))
            .child(
                glyph(self.icon, icon, Tone::TextMuted)
                    .when(live, |g| g.group_hover(GROUP, |s| s.text_color(Tone::Text))),
            )
            .when_some(self.on_click, |b, handler| {
                b.on_click(move |e, w, cx| handler(e, w, cx))
            })
            .tooltip(tooltip(self.label, self.keys))
    }
}
