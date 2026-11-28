//! The monitor contains either one decoded frame or a plainly labelled empty state.
use super::*;

fn registration_marks() -> Div {
    let mut marks = div().absolute().inset_0();
    for (top, left) in [(true, true), (true, false), (false, true), (false, false)] {
        let tick = div().absolute().size(px(11.)).border_color(rgb(LINE));
        let tick = if top {
            tick.top(px(14.)).border_t_1()
        } else {
            tick.bottom(px(14.)).border_b_1()
        };
        marks = marks.child(if left {
            tick.left(px(14.)).border_l_1()
        } else {
            tick.right(px(14.)).border_r_1()
        });
    }
    marks
}
impl Studio {
    pub(super) fn monitor(&self, l: layout::Layout, cx: &Context<Self>) -> Div {
        let mut well = col()
            .relative()
            .w_full()
            .h(px(l.stage_h))
            .items_center()
            .justify_center()
            .bg(rgb(WELL))
            .overflow_hidden();
        let datum = if let Some(frame) = &self.review {
            well = well.child(
                img(frame.image.clone())
                    .size_full()
                    .object_fit(ObjectFit::Contain),
            );
            format!("FRAME   /   {:.2} s", frame.time)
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
            well = well.child(registration_marks()).child(
                col()
                    .items_center()
                    .gap(px(12.))
                    .child(
                        row()
                            .size(px(44.))
                            .justify_center()
                            .rounded(px(9.))
                            .border_1()
                            .border_color(rgb(LINE))
                            .bg(rgb(PANEL))
                            .child(icon(Icon::Frame, 23., MUTED)),
                    )
                    .child(
                        col()
                            .items_center()
                            .gap(px(4.))
                            .child(text(head, 18., TEXT, FontWeight::MEDIUM))
                            .child(body(note)),
                    ),
            );
            "STILL FRAME".into()
        };
        col()
            .gap(px(13.))
            .child(
                row()
                    .justify_between()
                    .child(title("Take monitor"))
                    .child(mono("01  /  REVIEW", 11., QUIET)),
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
                                .child(icon(Icon::Frame, 14., QUIET))
                                .child(mono(datum, 11., MUTED)),
                        )
                        .child(self.review_button(cx)),
                ),
            )
    }
    pub(super) fn library_view(&self, cx: &Context<Self>) -> Div {
        let heading = row()
            .gap(px(8.))
            .child(text("Take library", 19., TEXT, FontWeight::SEMIBOLD))
            .child(
                mono(self.takes.len().to_string(), 11., MUTED)
                    .px(px(6.))
                    .rounded(px(4.))
                    .bg(rgb(RAISED)),
            );
        let section = col().gap(px(11.)).child(heading);
        if self.takes.is_empty() {
            return section.child(
                row()
                    .min_h(px(56.))
                    .px(px(14.))
                    .gap(px(10.))
                    .border_t_1()
                    .border_b_1()
                    .border_color(rgb(LINE))
                    .child(icon(Icon::Folder, 19., QUIET))
                    .child(body("No saved takes yet.")),
            );
        }
        let mut list = col().w_full().border_t_1().border_color(rgb(LINE));
        for (i, path) in self.takes.iter().enumerate() {
            let selected = self.take.as_ref() == Some(path);
            let line = row()
                .min_h(px(44.))
                .w_full()
                .gap(px(10.))
                .px(px(10.))
                .border_1()
                .border_color(transparent_black())
                .bg(rgb(if selected { TINT } else { SHELL }))
                .child(icon(
                    Icon::Folder,
                    16.,
                    if selected { ACCENT } else { QUIET },
                ))
                .child(
                    mono(name(path), 12., TEXT)
                        .min_w(px(0.))
                        .flex_1()
                        .truncate(),
                )
                .when(selected, |e| {
                    e.child(icon(Icon::Check, 14., ACCENT)).child(text(
                        "Selected",
                        11.,
                        ACCENT,
                        FontWeight::MEDIUM,
                    ))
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
                            .hover(|s| s.border_color(rgb(QUIET)))
                            .focus_visible(|s| s.border_color(rgb(TEXT)))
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
