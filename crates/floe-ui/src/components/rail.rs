//! The rail: a slim column at the window's right edge with the inspector's pages as
//! icon tabs at the top and tools under them at the bottom.
use super::{ClickHandler, glyph};
use crate::{
    design::*,
    ui::{panel, tooltip},
};
use gpui::{assets::IconName, base, prelude::*, *};

/// Lets a tab's icon follow the pointer over the tab.
const GROUP: &str = "rail-tab";

/// A column of icon tabs at the top and tools at the bottom, on a panel of its own.
/// It never folds: with the inspector folded away, its tabs bring it back.
///
/// The tabs are one tab stop; Up and Down move between them, Home and End go to the
/// first and the last, and Enter or Space opens the focused one. Each tab names its
/// page in a tooltip. More pages are more tabs: the window's smallest height holds
/// about ten before the column would need to scroll.
#[derive(IntoElement)]
pub struct Rail {
    id: ElementId,
    label: &'static str,
    tabs: Vec<RailTab>,
    tools: Vec<AnyElement>,
}

impl Rail {
    /// An empty rail whose tab list is named `label` for assistive technology.
    pub fn new(id: impl Into<ElementId>, label: &'static str) -> Self {
        Self {
            id: id.into(),
            label,
            tabs: Vec::new(),
            tools: Vec::new(),
        }
    }

    pub fn tabs(mut self, tabs: impl IntoIterator<Item = RailTab>) -> Self {
        self.tabs.extend(tabs);
        self
    }

    /// Tools at the bottom of the rail, apart from the pages: icon buttons that act
    /// on the whole take rather than on one page. Without tools the bottom is empty.
    pub fn tools(mut self, tools: impl IntoIterator<Item = AnyElement>) -> Self {
        self.tools.extend(tools);
        self
    }
}

impl RenderOnce for Rail {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let count = self.tabs.len();
        let tabs = self
            .tabs
            .into_iter()
            .enumerate()
            .map(|(i, tab)| tab.position(i + 1, count));
        panel()
            .w(px(size::RAIL))
            .h_full()
            .flex_none()
            .items_center()
            .justify_between()
            // The edge and the padding together leave 8 px around each tab.
            .p(px(space::S - size::HAIRLINE))
            .child(
                base::Tabs::new(self.id)
                    .axis(Axis::Vertical)
                    .aria_label(self.label)
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .children(tabs),
            )
            .when(!self.tools.is_empty(), |rail| {
                rail.child(
                    div()
                        .id("rail-tools")
                        .role(Role::Toolbar)
                        .aria_label("Tools")
                        .flex()
                        .flex_col()
                        .gap(px(space::XS))
                        .children(self.tools),
                )
            })
    }
}

/// One page of the inspector in the rail: its icon, `size::CONTROL` square. The page
/// on screen is filled with the faint accent, its icon drawn in the accent, and a
/// short accent bar marks it at the rail's inner edge. The others are muted icons
/// that brighten under the pointer. Keyboard focus colours the tab's edge, which is
/// reserved in every state.
#[derive(IntoElement)]
pub struct RailTab {
    id: ElementId,
    icon: IconName,
    name: &'static str,
    selected: bool,
    reason: Option<&'static str>,
    position: (usize, usize),
    on_click: Option<ClickHandler>,
}

impl RailTab {
    pub fn new(id: impl Into<ElementId>, icon: IconName, name: &'static str) -> Self {
        Self {
            id: id.into(),
            icon,
            name,
            selected: false,
            reason: None,
            position: (1, 1),
            on_click: None,
        }
    }

    /// The page this tab opens is on screen.
    pub fn selected(mut self, selected: bool) -> Self {
        self.selected = selected;
        self
    }

    /// Why the page cannot open here, shown in the tooltip of the disabled tab.
    pub fn unavailable(mut self, reason: Option<&'static str>) -> Self {
        self.reason = reason;
        self
    }

    pub fn on_click(
        mut self,
        handler: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click = Some(Box::new(handler));
        self
    }

    /// The tab's place in its list, counted from one, for assistive technology.
    fn position(mut self, position: usize, count: usize) -> Self {
        self.position = (position, count);
        self
    }
}

impl RenderOnce for RailTab {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let (selected, live) = (self.selected, self.reason.is_none());
        let tip: SharedString = match self.reason {
            Some(reason) => format!("{}: {reason}", self.name).into(),
            None => self.name.into(),
        };
        let tone = if selected {
            Tone::Accent
        } else {
            Tone::TextMuted
        };
        let icon = glyph(self.icon, size::ICON, tone).when(live && !selected, |g| {
            g.group_hover(GROUP, |s| s.text_color(Tone::Text))
        });
        base::Tab::new(self.id)
            .selected(selected)
            .disabled(!live)
            .accessibility_label(self.name)
            .set_position(self.position.0, self.position.1)
            .group(GROUP)
            .relative()
            .flex_none()
            .size(px(size::CONTROL))
            .rounded(px(radius::CONTROL))
            .border_1()
            .border_color(transparent_black())
            .focus_visible(|s| s.border_color(Tone::Accent))
            // A tab focuses itself on a press unless something has already claimed
            // the press, so it is claimed first: a click leaves focus where it was.
            .capture_any_mouse_down(|_, window, _| window.prevent_default())
            .when(selected, |t| t.bg(Tone::Selected).child(marker()))
            .when(live && !selected, |t| {
                t.cursor_pointer().hover(|s| s.bg(Tone::Hover))
            })
            .when(!live, |t| t.opacity(opacity::DISABLED))
            .child(icon)
            .when_some(self.on_click, |t, handler| {
                t.on_click(move |e, w, cx| handler(e, w, cx))
            })
            .tooltip(tooltip(tip, None))
    }
}

/// The accent bar beside the selected tab, centred on its icon in the gap between
/// the tab and the rail's inner edge. Positions are from the tab's padding box,
/// inside its 1 px edge.
fn marker() -> Div {
    let inset = size::HAIRLINE;
    div()
        .absolute()
        .left(px(-(space::S - space::XXS)))
        .top(px((size::CONTROL - size::ICON) / 2. - inset))
        .w(px(space::XXS))
        .h(px(size::ICON))
        .rounded_full()
        .bg(Tone::Accent)
}
