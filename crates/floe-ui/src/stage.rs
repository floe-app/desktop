//! The monitor contains either one decoded frame or a plainly labelled empty state.
use super::*;

impl Studio {
    pub(super) fn monitor(&self, l: layout::Layout, cx: &Context<Self>) -> Div {
        let mut well = col()
            .relative()
            .w_full()
            .h(px(l.stage_h))
            .items_center()
            .justify_center()
            .bg(Tone::App)
            .overflow_hidden();
        let datum = if let Some(frame) = &self.review {
            well = well.child(
                img(frame.image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
            format!("Frame at {:.2} s", frame.time)
        } else {
            let (head, note) = if self.rec.is_some() {
                (
                    "Capture in progress",
                    "Frame review resumes after you stop.",
                )
            } else if self.reading {
                ("Reading frame…", "Decoding the selected take.")
            } else if self.take.is_some() {
                (
                    "Frame ready to review",
                    "Preview a still from the selected take.",
                )
            } else {
                (
                    "No recorded frame",
                    "Record a take to see your desktop here.",
                )
            };
            well = well.child(
                col()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        row()
                            .size(px(44.))
                            .justify_center()
                            .rounded(px(radius::PANEL))
                            .border_1()
                            .border_color(Tone::BorderSubtle)
                            .bg(Tone::Elevated)
                            .child(icon(IconName::Scan, 23., Tone::TextSecondary)),
                    )
                    .child(
                        col()
                            .items_center()
                            .gap(px(4.))
                            .child(text(head, 18., Tone::Text, FontWeight::MEDIUM))
                            .child(label(note)),
                    ),
            );
            "Still preview".into()
        };
        col()
            .gap(px(13.))
            .child(
                row()
                    .justify_between()
                    .child(heading("Take monitor", font::XL)),
            )
            .child(
                panel().child(well).child(rule()).child(
                    row()
                        .h(px(48.))
                        .px(px(12.))
                        .justify_between()
                        .child(
                            row()
                                .gap(px(8.))
                                .child(icon(IconName::Scan, 14., Tone::TextTertiary))
                                .child(mono(datum, 11., Tone::TextSecondary)),
                        )
                        .child(self.review_button(cx)),
                ),
            )
    }
    pub(super) fn library_view(&self, cx: &Context<Self>) -> Div {
        let heading =
            row()
                .gap(px(8.))
                .child(text("Take library", 19., Tone::Text, FontWeight::SEMIBOLD));
        let section = col().gap(px(11.)).child(heading);
        if self.takes.is_empty() {
            return section.child(
                row()
                    .min_h(px(56.))
                    .px(px(14.))
                    .gap(px(10.))
                    .border_t_1()
                    .border_b_1()
                    .border_color(Tone::BorderSubtle)
                    .child(icon(IconName::Folder, 19., Tone::TextTertiary))
                    .child(label("No saved takes yet.")),
            );
        }
        let mut list = col().w_full().border_t_1().border_color(Tone::BorderSubtle);
        for (i, path) in self.takes.iter().enumerate() {
            let selected = self.take.as_ref() == Some(path);
            let line = row()
                .min_h(px(44.))
                .w_full()
                .gap(px(10.))
                .px(px(10.))
                .border_1()
                .border_color(transparent_black())
                .bg(if selected {
                    Tone::AccentSubtle
                } else {
                    Tone::Surface
                })
                .child(icon(
                    IconName::Folder,
                    16.,
                    if selected {
                        Tone::Accent
                    } else {
                        Tone::TextTertiary
                    },
                ))
                .child(
                    mono(name(path), 12., Tone::Text)
                        .min_w(px(0.))
                        .flex_1()
                        .truncate(),
                )
                .when(selected, |e| {
                    e.child(icon(IconName::Check, 14., Tone::Accent))
                });
            if self.busy() {
                list = list.child(line)
            } else {
                let p = path.clone();
                list = list.child(
                    self.desk_control(
                        line.id(("take", i))
                            .role(Role::RadioButton)
                            .aria_label(name(path))
                            .aria_toggled(selected.into())
                            .focusable()
                            .tab_stop(true)
                            .cursor_pointer()
                            .hover(|s| s.border_color(Tone::TextTertiary))
                            .focus_visible(|s| s.border_color(Tone::Text))
                            .on_click(cx.listener(move |s, _, w, cx| {
                                if !s.busy() && s.take.as_ref() != Some(&p) {
                                    s.clear_review(w, cx);
                                    s.take = Some(p.clone());
                                    s.output = None;
                                    s.message = Notice::info("Take selected.");
                                    cx.notify()
                                }
                            })),
                    ),
                )
            }
            list = list.child(rule());
        }
        section.child(list)
    }
}
