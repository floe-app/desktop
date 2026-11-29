//! Source facts from the saved settings, Windows pointer treatment and one explicit export.
use super::*;
use gpui::component::switch::Switch;

fn property(key: &'static str, value: impl Into<SharedString>) -> Div {
    row()
        .justify_between()
        .gap_2()
        .child(label(key))
        .child(text(value, 13., Tone::Text, FontWeight::MEDIUM))
}
fn section_tag(icon_id: IconName, caption: &'static str) -> Div {
    row()
        .gap(px(8.))
        .child(icon(icon_id, 16., Tone::TextTertiary))
        .child(text(caption, 12., Tone::TextSecondary, FontWeight::MEDIUM))
}
fn size_label(r: floe_capture::Resolution) -> String {
    match r.bounds() {
        Some((w, h)) => format!("Up to {w}×{h}"),
        None => "Native size".into(),
    }
}
impl Studio {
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
    pub(super) fn inspector(&self, cx: &Context<Self>) -> Div {
        let settings = &self.settings;
        let src = col()
            .gap(px(14.))
            .p(px(16.))
            .child(section_tag(IconName::Monitor, "Source"))
            .child(text(
                if self.supported {
                    floe_capture::source_label()
                } else {
                    "Unavailable"
                },
                18.,
                Tone::Text,
                FontWeight::MEDIUM,
            ));
        let src = if self.supported {
            src.child(
                col()
                    .gap(px(8.))
                    .child(property("Size", size_label(settings.resolution)))
                    .child(property("Frame rate", format!("{} fps", settings.fps)))
                    .child(property("Quality", settings.quality.label()))
                    .child(property(
                        "Microphone",
                        if settings.microphone { "On" } else { "Off" },
                    ))
                    .when(!cfg!(windows), |el| {
                        el.child(property("Pointer", "System cursor"))
                    }),
            )
            .when(cfg!(windows), |el| {
                el.child(rule()).child(
                    col()
                        .gap(px(10.))
                        .child(self.motion_option(true, cx))
                        .child(self.motion_option(false, cx)),
                )
            })
        } else {
            src.child(label("You can still review and export saved takes."))
        };
        let delivery = col()
            .p(px(16.))
            .gap(px(14.))
            .child(section_tag(IconName::Download, "Output"))
            .child(
                col()
                    .gap(px(8.))
                    .child(property("Format", "H.264 MP4"))
                    .child(property("Size", size_label(settings.resolution)))
                    .child(property("Framing", "Edge to edge")),
            )
            .child(
                Button::new("export")
                    .primary()
                    .w_full()
                    .label(if self.exporting {
                        "Exporting…"
                    } else {
                        "Export MP4"
                    })
                    .tooltip("E")
                    .loading(self.exporting)
                    .disabled(self.take.is_none() || self.busy())
                    .on_click(cx.listener(|s, _, _, cx| s.render_take(cx))),
            )
            .child(label(if self.take.is_some() {
                "Exports a new file. The source stays unchanged."
            } else {
                "Record or select a take to export."
            }));
        col()
            .gap(px(13.))
            .child(row().child(heading("Session", font::XL)))
            .child(panel().child(src).child(rule()).child(delivery))
    }
}
