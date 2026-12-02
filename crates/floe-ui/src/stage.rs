//! The frame and the bar under it. The frame holds one decoded still or a hint for
//! the next step; it is never a fabricated desktop.
use super::*;
use gpui::component::switch::Switch;

impl Studio {
    pub(super) fn canvas(&self, l: layout::Layout) -> Div {
        let well = col()
            .w_full()
            .items_center()
            .justify_center()
            .bg(Tone::Canvas)
            .rounded(px(radius::LARGE))
            .overflow_hidden()
            .map(|el| {
                if l.wide {
                    el.flex_1().min_h(px(size::CANVAS_MIN))
                } else {
                    el.h(px(l.canvas_h)).flex_none()
                }
            });
        if let Some(frame) = &self.review {
            return well.child(
                div()
                    .id("frame")
                    .role(Role::Image)
                    .aria_label(format!("Frame at {:.2} s", frame.time))
                    .size_full()
                    .child(
                        img(frame.image.clone())
                            .size_full()
                            .object_fit(ObjectFit::Contain),
                    ),
            );
        }
        // Hints only for what the keyboard can do right now.
        well.when(!self.busy(), |el| {
            if self.take.is_some() {
                el.child(key_hint("p", "to preview a frame"))
            } else if self.supported && !self.unreadable {
                el.child(key_hint("r", "to record"))
            } else {
                el
            }
        })
    }

    fn motion_option(&self, zoom: bool, cx: &Context<Self>) -> Switch {
        let (id, name, on) = if zoom {
            ("zoom", "Click to zoom", self.zoom)
        } else {
            ("smooth", "Smooth cursor", self.smooth)
        };
        Switch::new(id)
            .label(name)
            .accessibility_label(name)
            .checked(on)
            .disabled(self.busy())
            .on_click(cx.listener(move |s, checked: &bool, w, cx| {
                if !s.busy() {
                    s.clear_review(w, cx);
                    if zoom {
                        s.zoom = *checked
                    } else {
                        s.smooth = *checked
                    }
                    cx.notify()
                }
            }))
    }

    /// Facts about the selected take and what can be done with it. `scroll` is the
    /// scrolling column in the stacked layout, so keyboard focus stays in view.
    pub(super) fn action_bar(
        &self,
        scroll: Option<&ScrollHandle>,
        cx: &Context<Self>,
    ) -> Option<Div> {
        let take = self.selected()?;
        let busy = self.busy();
        let mut facts = Vec::new();
        if let Some(info) = take.info {
            facts.push(library::clock(info.duration.max(0.).round() as u64));
            facts.push(format!("{} fps", info.fps));
        }
        if let Some((w, h)) = take.size {
            facts.push(format!("{w}×{h}"));
        }
        let facts = row()
            .flex_1()
            .min_w_0()
            .gap(px(space::S))
            .when_some(self.review.as_ref(), |el, frame| {
                el.child(text(format!("Frame at {:.2} s", frame.time), Tone::Text).flex_none())
            })
            .child(
                text(facts.join(" · "), Tone::TextMuted)
                    .min_w_0()
                    .truncate(),
            );
        let keep_in_view = |focus: &FocusHandle, control: AnyElement| match scroll {
            Some(scroll) => focus::reveal(scroll, focus, control).into_any_element(),
            None => control,
        };
        let show = Button::new("show")
            .ghost()
            .label(if self.output.is_some() {
                "Show MP4"
            } else {
                "Show source"
            })
            .w(px(size::ACTION))
            .track_focus(&self.show_focus)
            .disabled(busy)
            .on_click(cx.listener(|s, _, _, cx| s.reveal(cx)));
        let preview = shortcut(
            "preview-tip",
            if self.review.is_some() {
                "Clear the frame"
            } else {
                "Preview a frame"
            },
            Some("p"),
            Button::new("preview")
                .ghost()
                .label(if self.reading() {
                    "Reading…"
                } else if self.review.is_some() {
                    "Clear frame"
                } else {
                    "Preview frame"
                })
                .loading(self.reading())
                .w(px(size::ACTION))
                .track_focus(&self.preview_focus)
                .disabled(busy)
                .on_click(cx.listener(|s, _, w, cx| s.request_review(w, cx))),
        );
        // Record is the window's commit action; without capture, Export takes its place.
        let export = shortcut(
            "export-tip",
            "Export a new MP4. The take is not changed.",
            Some("e"),
            Button::new("export")
                .map(|b| {
                    if self.supported {
                        b.secondary()
                    } else {
                        b.primary()
                    }
                })
                .label(if self.exporting() {
                    "Exporting…"
                } else {
                    "Export MP4"
                })
                .loading(self.exporting())
                .w(px(size::ACTION))
                .track_focus(&self.export_focus)
                .disabled(busy)
                .on_click(cx.listener(|s, _, _, cx| s.render_take(cx))),
        );
        Some(
            row()
                .w_full()
                .min_h(px(size::ACTION_BAR))
                .flex_none()
                .flex_wrap()
                .gap(px(space::S))
                .child(facts)
                .when(cfg!(windows), |el| {
                    el.child(self.motion_option(true, cx))
                        .child(self.motion_option(false, cx))
                })
                .child(keep_in_view(&self.show_focus, show.into_any_element()))
                .child(keep_in_view(
                    &self.preview_focus,
                    preview.into_any_element(),
                ))
                .child(keep_in_view(&self.export_focus, export.into_any_element())),
        )
    }
}
