//! The inspector describes the real backend, not a list of prospective features.
use super::*;

fn property(key: &'static str, value: impl Into<SharedString>) -> Div {
    row().justify_between().gap_2().child(body(key)).child(text(
        value,
        13.,
        TEXT,
        FontWeight::MEDIUM,
    ))
}
fn switch(on: bool, enabled: bool) -> Div {
    row()
        .w(px(30.))
        .h(px(17.))
        .px(px(3.))
        .rounded_full()
        .bg(rgb(if on && enabled { ACCENT } else { LINE }))
        .when(on, |e| e.justify_end())
        .child(dot(if on && enabled { ON_ACCENT } else { MUTED }, 11.))
}
impl Studio {
    fn motion_option(&self, zoom: bool, cx: &Context<Self>) -> AnyElement {
        let (id, name, on) = if zoom {
            ("zoom", "Click to zoom", self.zoom)
        } else {
            ("smooth", "Smooth cursor", self.smooth)
        };
        let enabled = !self.busy();
        let line = row()
            .h(px(29.))
            .justify_between()
            .px(px(4.))
            .gap_2()
            .rounded(px(5.))
            .border_1()
            .border_color(transparent_black())
            .child(text(name, 13., TEXT, FontWeight::NORMAL))
            .child(
                row()
                    .gap(px(7.))
                    .child(text(
                        if on { "On" } else { "Off" },
                        11.,
                        MUTED,
                        FontWeight::MEDIUM,
                    ))
                    .child(switch(on, enabled)),
            );
        if !enabled {
            return line.into_any_element();
        }
        line.id(id)
            .focusable()
            .tab_stop(true)
            .role(Role::Switch)
            .aria_label(name)
            .aria_toggled(if on { Toggled::True } else { Toggled::False })
            .cursor_pointer()
            .hover(|s| s.bg(rgb(RAISED)))
            .focus_visible(|s| s.border_color(rgb(TEXT)))
            .on_click(cx.listener(move |s, _, _, cx| {
                if !s.busy() {
                    if zoom {
                        s.zoom = !s.zoom;
                    } else {
                        s.smooth = !s.smooth;
                    }
                    cx.notify();
                }
            }))
            .into_any_element()
    }
    pub(super) fn inspector(&self, cx: &Context<Self>) -> Div {
        let source = if floe_capture::supported() {
            floe_capture::source_label()
        } else {
            "Capture unavailable"
        };
        let source_note = if !floe_capture::supported() {
            "Scene previews work in this session."
        } else if cfg!(windows) {
            "Records the entire virtual desktop."
        } else if cfg!(target_os = "macos") {
            "First screen input · experimental"
        } else {
            "Records the entire X11 display."
        };
        let capture = col()
            .p(px(16.))
            .gap(px(12.))
            .child(
                row()
                    .gap(px(8.))
                    .child(icon(Icon::Monitor, 17., ACCENT))
                    .child(label("Desktop source")),
            )
            .child(
                col()
                    .gap(px(3.))
                    .child(text(source, 16., TEXT, FontWeight::SEMIBOLD))
                    .child(body(source_note)),
            )
            .when(floe_capture::supported(), |el| {
                el.child(property("Frame rate", "30 fps"))
                    .child(property("Audio", "Not recorded"))
            });
        let motion = col().p(px(16.)).gap(px(8.)).child(label("Pointer motion"));
        let motion = if cfg!(windows) {
            motion
                .child(self.motion_option(true, cx))
                .child(self.motion_option(false, cx))
        } else if floe_capture::supported() {
            motion.child(body("The system cursor is part of the video. Zoom and smoothing use Windows pointer data."))
        } else {
            motion.child(body(
                "Click zoom and cursor smoothing are available with Windows capture.",
            ))
        };
        let setup = panel().child(capture).child(rule()).child(motion);
        let export_cmd = if self.take.is_some() && !self.busy() {
            button("export", "Export styled MP4")
                .aria_keyshortcuts("E")
                .on_click(cx.listener(|s, _, _, cx| s.render_take(cx)))
                .into_any_element()
        } else {
            inactive(if self.exporting {
                "Rendering MP4…"
            } else {
                "Export styled MP4"
            })
            .into_any_element()
        };
        let mut out = col().p(px(16.)).gap(px(12.)).child(
            row()
                .gap(px(8.))
                .child(icon(Icon::Export, 16., ACCENT))
                .child(label("Export")),
        );
        out = if let Some(p) = &self.take {
            out.child(
                col()
                    .gap(px(4.))
                    .child(mono(name(p), 11., TEXT).truncate())
                    .child(body(format!(
                        "{} scene · H.264 MP4",
                        self.presets[self.selected].name
                    ))),
            )
        } else {
            out.child(body(
                "Record a take to export a styled MP4. Your original stays untouched.",
            ))
        };
        col()
            .gap(px(14.))
            .child(title("Recording setup"))
            .child(setup)
            .child(panel().child(out.child(export_cmd)))
    }
}
