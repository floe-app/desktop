//! A bar of controls in three groups on one line, such as the transport row.
use crate::{design::*, ui::row};
use gpui::{prelude::*, *};

/// Three groups of controls on one line: leading, centre and trailing.
///
/// The sides share the width beside the centre, so the centre stays on the bar's
/// middle whatever the sides hold, and a side that runs out of room shrinks its own
/// content instead of pushing the centre. In each group controls sit `space::XS`
/// apart; a new tool joins a group as one more child, in reading order.
#[derive(IntoElement)]
pub struct Toolbar {
    id: ElementId,
    label: &'static str,
    leading: Vec<AnyElement>,
    center: Vec<AnyElement>,
    trailing: Vec<AnyElement>,
}

impl Toolbar {
    /// An empty bar, `size::ACTION_BAR` tall, named `label` for assistive technology.
    pub fn new(id: impl Into<ElementId>, label: &'static str) -> Self {
        Self {
            id: id.into(),
            label,
            leading: Vec::new(),
            center: Vec::new(),
            trailing: Vec::new(),
        }
    }

    /// Adds `item` at the end of the group on the left.
    pub fn leading(mut self, item: impl IntoElement) -> Self {
        self.leading.push(item.into_any_element());
        self
    }

    /// Adds `item` at the end of the group in the middle.
    pub fn center(mut self, item: impl IntoElement) -> Self {
        self.center.push(item.into_any_element());
        self
    }

    /// Adds `item` at the end of the group on the right.
    pub fn trailing(mut self, item: impl IntoElement) -> Self {
        self.trailing.push(item.into_any_element());
        self
    }
}

impl RenderOnce for Toolbar {
    fn render(self, _: &mut Window, _: &mut App) -> impl IntoElement {
        let group = || row().gap(px(space::XS));
        row()
            .id(self.id)
            .role(Role::Toolbar)
            .aria_label(self.label)
            .w_full()
            .h(px(size::ACTION_BAR))
            .flex_none()
            .gap(px(space::M))
            .child(group().flex_1().min_w_0().children(self.leading))
            .child(group().flex_none().children(self.center))
            .child(
                group()
                    .flex_1()
                    .min_w_0()
                    .justify_end()
                    .children(self.trailing),
            )
    }
}
