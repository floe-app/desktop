//! A button with a label, such as Record, Export or Done.
use super::{ClickHandler, focus_handle, glyph, keep_focus, shows_focus};
use crate::{design::*, ui::tooltip};
use gpui::{
    assets::IconName,
    base,
    component::{Sizable as _, ThemeStyled as _, spinner::Spinner},
    prelude::*,
    *,
};

/// What a button is for, which sets how strongly it is drawn.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The one step to take next, such as Export or Done: the accent fill. One per
    /// screen.
    Primary,
    /// A plain choice, such as Choose…: a raised neutral fill.
    Secondary,
    /// A step aside, such as Cancel: no fill until the pointer is over it.
    Ghost,
    /// Record: a dark red tint, so it reads as the button that records while the
    /// accent fill stays Export's.
    Record,
    /// Stop while recording: solid red, the strongest thing in the window.
    Stop,
}

/// The tones of one kind of button.
struct Fills {
    /// At rest; `None` for no fill.
    rest: Option<Tone>,
    hover: Tone,
    pressed: Tone,
    /// The label and the icon.
    ink: Tone,
}

impl Kind {
    fn fills(self) -> Fills {
        let (rest, hover, pressed, ink) = match self {
            Kind::Primary => (
                Some(Tone::Accent),
                Tone::AccentHover,
                Tone::AccentPressed,
                Tone::OnAccent,
            ),
            Kind::Secondary => (
                Some(Tone::Raised),
                Tone::RaisedHover,
                Tone::Hover,
                Tone::Text,
            ),
            Kind::Ghost => (None, Tone::Hover, Tone::Raised, Tone::Text),
            Kind::Record => (
                Some(Tone::RecordButton),
                Tone::RecordButtonHover,
                Tone::RecordButtonPressed,
                Tone::Text,
            ),
            Kind::Stop => (
                Some(Tone::Stop),
                Tone::StopHover,
                Tone::StopPressed,
                Tone::OnStop,
            ),
        };
        Fills {
            rest,
            hover,
            pressed,
            ink,
        }
    }
}

/// A labelled button, `size::CONTROL` high. An icon or a mark can lead the label;
/// while its work runs, a spinner takes their place and the button cannot be
/// pressed again.
#[derive(IntoElement)]
pub struct Button {
    id: ElementId,
    kind: Kind,
    label: SharedString,
    icon: Option<IconName>,
    mark: Option<AnyElement>,
    loading: bool,
    disabled: bool,
    width: Option<f32>,
    accessibility_label: Option<SharedString>,
    tooltip: Option<(SharedString, Option<&'static str>)>,
    focus: Option<FocusHandle>,
    on_click: Option<ClickHandler>,
}

impl Button {
    pub fn new(id: impl Into<ElementId>, kind: Kind, label: impl Into<SharedString>) -> Self {
        Self {
            id: id.into(),
            kind,
            label: label.into(),
            icon: None,
            mark: None,
            loading: false,
            disabled: false,
            width: None,
            accessibility_label: None,
            tooltip: None,
            focus: None,
            on_click: None,
        }
    }

    /// An icon before the label.
    pub fn icon(mut self, icon: IconName) -> Self {
        self.icon = Some(icon);
        self
    }

    /// A drawn mark before the label, such as Record's red dot.
    pub fn mark(mut self, mark: impl IntoElement) -> Self {
        self.mark = Some(mark.into_any_element());
        self
    }

    /// Work under way, such as Saving…: a spinner leads the label.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// A fixed width, so a button that changes its label does not move its
    /// neighbours.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The name assistive technology reads, when the label alone says too little.
    pub fn accessibility_label(mut self, label: impl Into<SharedString>) -> Self {
        self.accessibility_label = Some(label.into());
        self
    }

    /// A tooltip naming the action, with its shortcut when it has one.
    pub fn tooltip(mut self, tip: impl Into<SharedString>, keys: Option<&'static str>) -> Self {
        self.tooltip = Some((tip.into(), keys));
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

impl RenderOnce for Button {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let fills = self.kind.fills();
        let focus = focus_handle(&self.id, self.focus, window, cx);
        let ring = shows_focus(&focus, window);
        let live = !self.disabled && !self.loading;
        let lead = if self.loading {
            Some(
                Spinner::new()
                    .with_size(px(size::ICON))
                    .color(fills.ink.hsla())
                    .into_any_element(),
            )
        } else {
            self.mark.or_else(|| {
                self.icon
                    .map(|icon| glyph(icon, size::ICON, fills.ink).into_any_element())
            })
        };
        base::Button::new(self.id)
            .track_focus(&focus)
            .disabled(!live)
            .when_some(self.accessibility_label, |b, label| {
                b.accessibility_label(label)
            })
            .flex_none()
            .h(px(size::CONTROL))
            .when_some(self.width, |b, width| b.w(px(width)))
            .px(px(space::M))
            .gap(px(space::S))
            .rounded(px(radius::CONTROL))
            .text_size(px(font::BODY))
            .text_color(fills.ink)
            .when_some(fills.rest, |b, fill| b.bg(fill))
            .hover(|s| s.bg(fills.hover))
            .active(|s| s.bg(fills.pressed))
            .when(live, |b| b.cursor_pointer().on_any_mouse_down(keep_focus))
            .when(self.disabled, |b| b.opacity(opacity::DISABLED))
            .when(self.loading && !self.disabled, |b| b.opacity(opacity::BUSY))
            .when(ring, |b| b.focus_ring_style(window, cx))
            .children(lead)
            .child(self.label)
            .when_some(self.on_click, |b, handler| {
                b.on_click(move |e, w, cx| handler(e, w, cx))
            })
            .when_some(self.tooltip, |b, (tip, keys)| {
                b.tooltip(tooltip(tip, if live { keys } else { None }))
            })
    }
}
