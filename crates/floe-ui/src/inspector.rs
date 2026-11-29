//! Read-only source facts, Windows pointer treatment and one explicit export action.
use super::*;

fn property(key: &'static str, value: &'static str) -> Div {
    row().justify_between().gap_2().child(body(key)).child(text(
        value,
        13.,
        TEXT,
        FontWeight::MEDIUM,
    ))
}
fn section_tag(icon_id: Icon, caption: &'static str) -> Div {
    row()
        .gap(px(8.))
        .child(icon(icon_id, 16., ACCENT))
        .child(mono(caption, 11., ACCENT))
}
impl Studio {
    fn motion_option(&self, zoom: bool, cx: &Context<Self>) -> AnyElement {
        let (id, name, on) = if zoom {
            ("zoom", "Click to zoom", self.zoom)
        } else {
            ("smooth", "Smooth cursor", self.smooth)
        };
        let switch = row()
            .w(px(29.))
            .h(px(17.))
            .px(px(3.))
            .rounded_full()
            .bg(rgb(if on { BRAND } else { LINE }))
            .when(on, |e| e.justify_end())
            .child(dot(TEXT, 11.));
        let line = row()
            .min_h(px(30.))
            .justify_between()
            .px(px(3.))
            .rounded(px(4.))
            .border_1()
            .border_color(transparent_black())
            .child(body(name))
            .child(
                row()
                    .gap(px(6.))
                    .child(text(
                        if on { "On" } else { "Off" },
                        11.,
                        MUTED,
                        FontWeight::NORMAL,
                    ))
                    .child(switch),
            );
        if self.busy() {
            return line.into_any_element();
        }
        self.desk_control(
            line.id(id)
                .focusable()
                .tab_stop(true)
                .role(Role::Switch)
                .aria_label(name)
                .aria_toggled(on.into())
                .cursor_pointer()
                .hover(|s| s.bg(rgb(RAISED)))
                .focus_visible(|s| s.border_color(rgb(TEXT)))
                .on_click(cx.listener(move |s, _, w, cx| {
                    if !s.busy() {
                        s.clear_review(w, cx);
                        if zoom {
                            s.zoom = !s.zoom
                        } else {
                            s.smooth = !s.smooth
                        }
                        cx.notify()
                    }
                })),
        )
        .into_any_element()
    }
    pub(super) fn inspector(&self, cx: &Context<Self>) -> Div {
        let src = col()
            .gap(px(14.))
            .p(px(16.))
            .child(section_tag(Icon::Monitor, "SOURCE"))
            .child(text(
                if self.supported {
                    floe_capture::source_label()
                } else {
                    "Unavailable"
                },
                18.,
                TEXT,
                FontWeight::MEDIUM,
            ));
        let src = if self.supported {
            src.child(
                col()
                    .gap(px(8.))
                    .child(property("Capture rate", "30 fps"))
                    .child(property("Audio", "Not recorded"))
                    .when(!cfg!(windows), |el| {
                        el.child(property("Pointer", "System cursor"))
                    }),
            )
            .when(cfg!(windows), |el| {
                el.child(rule()).child(
                    col()
                        .gap(px(2.))
                        .child(self.motion_option(true, cx))
                        .child(self.motion_option(false, cx)),
                )
            })
        } else {
            src.child(body("You can still review and export saved takes."))
        };
        let export_cmd = if self.take.is_some() && !self.busy() {
            self.desk_control(
                button("export", "Export MP4")
                    .aria_keyshortcuts("E")
                    .w_full()
                    .on_click(cx.listener(|s, _, _, cx| s.render_take(cx))),
            )
            .into_any_element()
        } else {
            inactive(if self.exporting {
                "Exporting…"
            } else {
                "Export MP4"
            })
            .w_full()
            .into_any_element()
        };
        let delivery = col()
            .p(px(16.))
            .gap(px(14.))
            .child(section_tag(Icon::Export, "OUTPUT"))
            .child(
                col()
                    .gap(px(8.))
                    .child(property("Format", "H.264 / MP4"))
                    .child(property("Framing", "Edge to edge")),
            )
            .child(export_cmd)
            .child(body(if self.take.is_some() {
                "Exports a new file. The source stays unchanged."
            } else {
                "Record or select a take to export."
            }));
        col()
            .gap(px(13.))
            .child(row().justify_between().child(title("Session")).child(mono(
                "02  /  SETUP",
                11.,
                QUIET,
            )))
            .child(panel().child(src).child(rule()).child(delivery))
    }
}
