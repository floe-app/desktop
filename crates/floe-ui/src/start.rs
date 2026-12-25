//! With no open project the entire window is a launcher. These are the same
//! actions as in the editor, not a second set of recording or picker state.
use super::*;
use components::{divider, glyph};

/// A whole row is one button, including its description and keyboard hint.
fn action(
    id: &'static str,
    icon: impl IntoElement,
    name: &'static str,
    note: Option<SharedString>,
    keys: &'static str,
    enabled: bool,
    cx: &App,
) -> base::Button {
    let label = match &note {
        Some(note) => SharedString::from(format!("{name}. {note}")),
        None => name.into(),
    };
    base::Button::new(id)
        .accessibility_label(label)
        .disabled(!enabled)
        .w_full()
        .flex_none()
        .gap(px(space::M))
        .px(px(space::M))
        .py(px(space::S))
        .rounded(px(radius::CONTROL))
        .border_1()
        .border_color(transparent_black())
        .focus_visible(|s| s.border_color(Tone::Accent))
        .hover(|s| s.bg(Tone::Hover))
        .active(|s| s.bg(Tone::Raised))
        .when(!enabled, |b| b.opacity(opacity::DISABLED))
        .child(
            row()
                .size(px(size::CONTROL_SMALL))
                .justify_center()
                .child(icon),
        )
        .child(
            col()
                .flex_1()
                .min_w_0()
                .gap(px(space::XXS))
                .child(strong(name))
                .children(note.map(|s| small(s, Tone::TextMuted))),
        )
        .when(enabled, |b| {
            b.cursor_pointer()
                .children(keycap(keys, cx.platform_info().os))
                .tooltip(tooltip(name, Some(keys)))
        })
}

impl Studio {
    pub(super) fn start_view(&self, cx: &Context<Self>) -> Stateful<Div> {
        let idle = !self.busy();
        let facts = if self.tools_checked {
            stage::recording_facts(&self.settings).into()
        } else {
            "Checking recording support…".into()
        };
        let record = action(
            "start-record",
            record_mark(),
            "Record screen",
            Some(facts),
            "r",
            self.can_record(),
            cx,
        )
        .on_click(cx.listener(|s, _, w, cx| s.toggle(w, cx)));
        let open = action(
            "start-open",
            glyph(IconName::FolderOpen, size::ICON, Tone::Accent),
            "Open project",
            Some("Select a .floe folder or an older take".into()),
            "secondary-o",
            idle,
            cx,
        )
        .on_click(cx.listener(|s, _, w, cx| s.choose_project(w, cx)));
        let settings = action(
            "start-settings",
            glyph(IconName::Settings, size::ICON, Tone::TextMuted),
            "Settings",
            None,
            "secondary-,",
            idle,
            cx,
        )
        .on_click(cx.listener(|s, _, w, cx| s.open_settings(w, cx)));
        let actions = panel()
            .w_full()
            .p(px(space::S))
            .gap(px(space::XS))
            .child(record)
            .child(open)
            .child(divider())
            .child(settings);
        // A missing recorder must not hide Open or Settings. Scroll the group
        // together if a long explanation and the retry action need more room.
        div()
            .id("start")
            .role(Role::Group)
            .aria_label("Start")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .child(
                col()
                    .m_auto()
                    .w(px(size::START))
                    .p(px(space::L))
                    .items_center()
                    .gap(px(space::L))
                    .child(img(assets::MARK).size(px(size::START_MARK)))
                    .child(actions)
                    .children(self.problem_in_frame().map(|p| self.problem_notice(p, cx))),
            )
    }
}
