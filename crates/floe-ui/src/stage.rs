//! The frame and the bar under it. The frame holds one decoded still or a hint for
//! the next step; it is never a fabricated desktop.
use super::*;

impl Studio {
    pub(super) fn canvas(&self, l: layout::Layout, cx: &Context<Self>) -> Div {
        // Reports the well's laid-out size, so the still is composed for exactly the
        // room it is drawn in.
        let this = cx.entity().downgrade();
        let probe = gpui::canvas(
            move |bounds, window, cx| {
                let scale = window.scale_factor();
                let (w, h): (f32, f32) = (bounds.size.width.into(), bounds.size.height.into());
                this.update(cx, |s, cx| s.fit_still(w, h, scale, cx)).ok();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full();
        let well = col()
            .relative()
            .child(probe)
            .w_full()
            .items_center()
            .justify_center()
            // The composed frame brings its own backdrop; the well only shows behind
            // hints, so a frame never sits in black bars.
            .when(self.review.is_none(), |el| el.bg(Tone::Canvas))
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
            // Drawn at its own size, one image pixel per screen pixel: the still is
            // composed for the frame area, and scaling it again on screen, even by a
            // percent, blurs text. Only a still larger than the area is scaled down.
            let pixels = frame.image.size(0);
            let scale = self.still_scale.max(0.5);
            return well.child(
                div()
                    .id("frame")
                    .role(Role::Image)
                    .aria_label(format!("Frame at {}", playhead::timecode(frame.time)))
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        img(frame.image.clone())
                            .flex_none()
                            .w(px(pixels.width.0 as f32 / scale))
                            .h(px(pixels.height.0 as f32 / scale))
                            .max_w_full()
                            .max_h_full()
                            .object_fit(ObjectFit::ScaleDown),
                    ),
            );
        }
        // While a take's frame is being read the well stays empty; a hint there would
        // only flash. Without a take, it says how to start.
        well.when(
            !self.busy() && self.take.is_none() && self.supported && !self.unreadable,
            |el| el.child(key_hint("r", "to record")),
        )
    }

    /// Show the MP4 in its folder, or the take's source before any export. Beside the
    /// take's name in the top bar.
    pub(super) fn show_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        self.selected()?;
        if self.recording().is_some() {
            return None;
        }
        let (tip, label) = if self.output.is_some() {
            ("Show the MP4 in its folder", "Show MP4")
        } else {
            ("Show the source in its folder", "Show source")
        };
        Some(shortcut(
            "show-tip",
            tip,
            None,
            Button::new("show")
                .ghost()
                .icon(IconName::FolderOpen)
                .accessibility_label(label)
                .track_focus(&self.show_focus)
                .disabled(self.busy())
                .on_click(cx.listener(|s, _, _, cx| s.reveal(cx))),
        ))
    }

    /// Export, at the right end of the top bar while a take is selected. While
    /// exporting, the same button keeps its place, size and look and becomes Cancel;
    /// progress is in a toast over the frame.
    pub(super) fn export_button(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        self.selected()?;
        let exporting = self.export_watch.is_some();
        Some(shortcut(
            "export-tip",
            if exporting {
                "Stop the export. Nothing is saved."
            } else {
                "Export a new MP4. The take is not changed."
            },
            Some(if exporting { "escape" } else { "e" }),
            Button::new("export")
                .primary()
                .label(if exporting { "Cancel" } else { "Export MP4" })
                .w(px(size::ACTION))
                .track_focus(&self.export_focus)
                .disabled(
                    self.recording().is_some()
                        || self.export_watch.as_ref().is_some_and(|w| w.cancelling()),
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    if s.exporting() {
                        s.cancel_export(cx)
                    } else {
                        s.render_take(cx)
                    }
                })),
        ))
    }
}
