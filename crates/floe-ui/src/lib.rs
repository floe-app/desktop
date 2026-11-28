//! GPUI owns the UI thread. Capture and export never encode frames in a render callback.
mod design;
mod review;
mod session;
use design::*;
use floe_capture::{Recording, State};
use floe_core::{Scene, ScenePreset, Smoothing};
use gpui::{prelude::*, *};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

pub struct Studio {
    focus: FocusHandle,
    presets: Vec<ScenePreset>,
    selected: usize,
    zoom: bool,
    smooth: bool,
    poster: Option<((usize, u32, u32), Arc<RenderImage>)>,
    thumbs: Vec<Arc<RenderImage>>,
    rec: Option<Recording>,
    takes: Vec<PathBuf>,
    take: Option<PathBuf>,
    output: Option<PathBuf>,
    exporting: bool,
    message: String,
    takes_page: bool,
    loading_review: bool,
    review: Option<review::ReviewImage>,
}
fn takes() -> Vec<PathBuf> {
    let mut v = floe_capture::library()
        .ok()
        .and_then(|p| fs::read_dir(p).ok())
        .into_iter()
        .flatten()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.join("take.json").is_file())
        .collect::<Vec<_>>();
    v.sort_unstable_by(|a, b| b.cmp(a));
    v
}
fn name(p: &Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
fn clock(s: u64) -> String {
    format!("{:02}:{:02}", s / 60, s % 60)
}
impl Studio {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        let presets = floe_core::scene::presets();
        let thumbs = presets
            .iter()
            .map(|p| design::image(&p.scene, 70, 38))
            .collect();
        let takes = takes();
        let take = takes.first().cloned();
        let weak = cx.weak_entity();
        w.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |s, cx| {
                if s.busy() {
                    if let Some(r) = &s.rec {
                        r.stop();
                    }
                    s.message =
                        "Finishing your work. Close the window again when it is saved.".into();
                    cx.notify();
                    false
                } else {
                    true
                }
            })
            .unwrap_or(true)
        });
        Self {
            focus,
            presets,
            selected: 0,
            zoom: true,
            smooth: true,
            poster: None,
            thumbs,
            rec: None,
            takes,
            take,
            output: None,
            exporting: false,
            message: String::new(),
            takes_page: false,
            loading_review: false,
            review: None,
        }
    }
    fn scene(&self) -> Scene {
        let mut s = self.presets[self.selected].scene.clone();
        s.zoom.enabled = self.zoom;
        s.cursor.smoothing = if self.smooth {
            Smoothing::Smooth
        } else {
            Smoothing::Off
        };
        s
    }
    fn busy(&self) -> bool {
        self.exporting || self.rec.is_some()
    }
    fn select(&mut self, i: usize, cx: &mut Context<Self>) {
        self.selected = i;
        cx.notify()
    }
    fn stage(&mut self, width: f32, w: &mut Window, cx: &mut Context<Self>) -> Div {
        let h = 232.;
        if let Some(frame) = self.current_review() {
            return div()
                .relative()
                .overflow_hidden()
                .w(px(width))
                .h(px(h))
                .rounded_lg()
                .bg(rgb(0x080f11))
                .child(
                    img(frame.image.clone())
                        .absolute()
                        .inset_0()
                        .size_full()
                        .object_fit(ObjectFit::Contain),
                )
                .child(
                    div()
                        .absolute()
                        .top(px(12.))
                        .left(px(12.))
                        .px_2()
                        .py_1()
                        .rounded_sm()
                        .bg(rgb(INK))
                        .child(cap(format!("TAKE FRAME   /   {:.2} s", frame.time))),
                );
        }
        let scale = w.scale_factor();
        let key = (
            self.selected,
            (width * scale).round().clamp(1., 4096.) as u32,
            (h * scale).round().clamp(1., 2048.) as u32,
        );
        if self.poster.as_ref().map(|(k, _)| *k) != Some(key) {
            if let Some((_, old)) = self.poster.take() {
                cx.drop_image(old, Some(w))
            }
            self.poster = Some((
                key,
                design::image(&self.presets[self.selected].scene, key.1, key.2),
            ))
        }
        let p = &self.presets[self.selected];
        let im = self.poster.as_ref().unwrap().1.clone();
        let plaque = col()
            .gap_1()
            .px_4()
            .py_3()
            .bg(rgb(INK))
            .rounded_sm()
            .child(cap(format!("FIELD STUDY   /   {:02}", self.selected + 1)))
            .child(typo(p.name, 32., PAPER, FontWeight::BOLD));
        div()
            .relative()
            .overflow_hidden()
            .w(px(width))
            .h(px(h))
            .rounded_lg()
            .child(img(im).absolute().inset_0().size_full())
            .child(div().absolute().left(px(18.)).bottom(px(18.)).child(plaque))
            .child(
                div()
                    .absolute()
                    .right(px(14.))
                    .top(px(14.))
                    .px_2()
                    .py_1()
                    .rounded_sm()
                    .bg(rgb(INK))
                    .child(cap("BACKDROP PREVIEW")),
            )
    }
    fn scenes(&self, cx: &mut Context<Self>) -> Div {
        let mut wrap = row().flex_wrap().gap_2();
        for (i, p) in self.presets.iter().enumerate() {
            let active = self.selected == i;
            let tile = div()
                .id(("scene", i))
                .focusable()
                .tab_stop(true)
                .role(Role::Button)
                .aria_label(format!(
                    "Scene {}{}",
                    p.name,
                    if active { ", selected" } else { "" }
                ))
                .cursor_pointer()
                .hover(|s| s.border_color(rgb(ICE)))
                .focus_visible(|s| s.border_color(rgb(PAPER)))
                .border_1()
                .border_color(rgb(if active { ICE } else { LINE }))
                .rounded_md()
                .bg(rgb(if active { 0x263c39 } else { PANEL }))
                .flex()
                .items_center()
                .gap_2()
                .p_1()
                .pr_2()
                .child(
                    img(self.thumbs[i].clone())
                        .w(px(32.))
                        .h(px(23.))
                        .rounded_sm(),
                )
                .child(typo(
                    p.name,
                    12.,
                    if active { ICE } else { PAPER },
                    FontWeight::MEDIUM,
                ))
                .on_click(cx.listener(move |s, _, _, cx| s.select(i, cx)));
            wrap = wrap.child(tile)
        }
        wrap
    }
    fn controls(&self, cx: &mut Context<Self>) -> Div {
        let state = self.rec.as_ref().map(|r| r.status());
        let busy = self.busy();
        let can_record = floe_capture::supported()
            && !self.exporting
            && !matches!(
                state,
                Some(State::Finalizing | State::Saved(_) | State::Error(_))
            );
        let (rec_text, fill) = match state {
            Some(State::Recording(_)) => ("Stop recording", HOT),
            Some(State::Starting) => ("Cancel start", HOT),
            Some(State::Finalizing) => ("Saving take…", PANEL),
            _ if self.exporting => ("Export in progress", PANEL),
            _ if !floe_capture::supported() => ("Preview only", PANEL),
            _ => ("Start recording", ICE),
        };
        let platform = if cfg!(windows) {
            "Click-driven motion"
        } else {
            "System cursor in source"
        };
        let mut card = col()
            .gap_3()
            .p_4()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(LINE))
            .rounded_lg()
            .child(cap("02    /    CAPTURE DESK"))
            .child(typo("Recording setup", 22., PAPER, FontWeight::SEMIBOLD))
            .child(rule())
            .child(cap("SOURCE"))
            .child(typo(
                floe_capture::source_label(),
                16.,
                PAPER,
                FontWeight::MEDIUM,
            ))
            .child(typo(
                if floe_capture::supported() {
                    "Entire display  ·  30 fps  ·  No audio"
                } else {
                    "Preview only in this session"
                },
                12.,
                MUTED,
                FontWeight::NORMAL,
            ))
            .child(rule())
            .child(cap("POINTER"))
            .child(typo(platform, 14., PAPER, FontWeight::MEDIUM));
        if cfg!(windows) {
            card = card.child(
                row()
                    .gap_2()
                    .child(
                        button(
                            "zoom",
                            if self.zoom { "Zoom on" } else { "Zoom off" },
                            INK,
                            ICE,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.zoom = !s.zoom;
                            cx.notify()
                        })),
                    )
                    .child(
                        button(
                            "smooth",
                            if self.smooth {
                                "Smooth on"
                            } else {
                                "Smooth off"
                            },
                            INK,
                            ICE,
                        )
                        .on_click(cx.listener(|s, _, _, cx| {
                            s.smooth = !s.smooth;
                            cx.notify()
                        })),
                    ),
            );
        } else {
            card = card.child(typo(
                "Auto-zoom and smoothing use Windows pointer data.",
                12.,
                MUTED,
                FontWeight::NORMAL,
            ))
        }
        let export_active = self.take.is_some() && !busy;
        let capture_button = if can_record {
            button("record", rec_text, fill, INK)
                .aria_keyshortcuts("R")
                .on_click(cx.listener(|s, _, _, cx| s.toggle(cx)))
                .into_any_element()
        } else {
            inactive(rec_text).into_any_element()
        };
        let export_button = if export_active {
            button("export", "Export styled MP4", INK, PAPER)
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
        card.child(rule())
            .child(capture_button)
            .child(export_button)
            .child(typo(
                "Export uses the selected take and current scene.",
                12.,
                MUTED,
                FontWeight::NORMAL,
            ))
    }
    fn library_view(&self, cx: &mut Context<Self>) -> Div {
        let mut panel = col()
            .gap_2()
            .child(cap("01    /    TAKE LIBRARY"))
            .child(typo("Local takes", 28., PAPER, FontWeight::BOLD));
        if self.takes.is_empty() {
            return panel.child(typo(
                "No recordings yet. Start one from the capture desk.",
                15.,
                MUTED,
                FontWeight::NORMAL,
            ));
        }
        for (i, p) in self.takes.iter().enumerate() {
            let path = p.clone();
            let selected = self.take.as_ref() == Some(p);
            panel = panel.child(
                button(
                    ("take", i),
                    &format!(
                        "{}    {}",
                        if selected { "Selected  /" } else { "Take  /" },
                        name(p)
                    ),
                    if selected { 0x263c39 } else { PANEL },
                    PAPER,
                )
                .on_click(cx.listener(move |s, _, _, cx| {
                    s.take = Some(path.clone());
                    s.output = None;
                    s.message = "Take selected for export.".into();
                    cx.notify()
                })),
            );
        }
        panel
    }
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let ww = f32::from(w.viewport_size().width);
        let compact = ww < 850.;
        let content = (ww - 48.).max(200.);
        let left = if compact {
            content
        } else {
            content - 290. - 20.
        };
        let (state, accent) = if self.exporting {
            ("RENDERING".to_string(), ICE)
        } else {
            match self.rec.as_ref().map(|r| r.status()) {
                Some(State::Starting) => ("STARTING".into(), HOT),
                Some(State::Recording(t)) => {
                    (format!("REC     {}", clock(t.elapsed().as_secs())), HOT)
                }
                Some(State::Finalizing) => ("SAVING".into(), HOT),
                _ => ("STANDBY".into(), ICE),
            }
        };
        let header = row()
            .justify_between()
            .child(
                row()
                    .gap_3()
                    .child(mark())
                    .child(typo("floe", 29., PAPER, FontWeight::BOLD))
                    .child(cap("/   RECORDING STUDIO")),
            )
            .child(
                row()
                    .gap_2()
                    .child(div().size(px(7.)).rounded_full().bg(rgb(accent)))
                    .child(typo(state, 11., accent, FontWeight::BOLD)),
            );
        let nav = row()
            .gap_2()
            .child(
                button(
                    "studio-tab",
                    "Studio",
                    if !self.takes_page { 0x30433e } else { PANEL },
                    PAPER,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.takes_page = false;
                    cx.notify()
                })),
            )
            .child(
                button(
                    "takes-tab",
                    &format!("Takes   {}", self.takes.len()),
                    if self.takes_page { 0x30433e } else { PANEL },
                    PAPER,
                )
                .on_click(cx.listener(|s, _, _, cx| {
                    s.takes_page = true;
                    s.takes = takes();
                    cx.notify()
                })),
            );
        let main = if self.takes_page {
            self.library_view(cx)
        } else {
            col()
                .gap_3()
                .child(
                    row()
                        .justify_between()
                        .child(cap("01    /    SCENE LIBRARY"))
                        .child(self.review_button(cx)),
                )
                .child(self.stage(left, w, cx))
                .child(
                    row()
                        .justify_between()
                        .child(typo("Scene collection", 18., PAPER, FontWeight::SEMIBOLD))
                        .child(cap(format!("{:02}   PRESETS", self.presets.len()))),
                )
                .child(self.scenes(cx))
                .child(typo(
                    self.presets[self.selected].tagline,
                    13.,
                    MUTED,
                    FontWeight::NORMAL,
                ))
        };
        let controls = self.controls(cx);
        let content_area = if compact {
            col()
        } else {
            div().flex().flex_row().items_start()
        }
        .gap(px(20.))
        .child(main.w(px(left)))
        .child(controls.w(px(if compact { content } else { 290. })));
        let foot = row()
            .flex_wrap()
            .gap_3()
            .justify_between()
            .child(
                typo(
                    if self.message.is_empty() {
                        if self.take.is_some() {
                            "Ready to export a saved take."
                        } else {
                            "Your takes stay on this device."
                        }
                    } else {
                        &self.message
                    },
                    13.,
                    if self.message.is_empty() {
                        MUTED
                    } else {
                        PAPER
                    },
                    FontWeight::NORMAL,
                )
                .flex_1(),
            )
            .child(if self.take.is_some() || self.output.is_some() {
                button(
                    "reveal",
                    if self.output.is_some() {
                        "Show export"
                    } else {
                        "Show file"
                    },
                    INK,
                    MUTED,
                )
                .on_click(cx.listener(|s, _, _, cx| s.reveal(cx)))
                .into_any_element()
            } else {
                cap("R  Record     /     ← →  Scene").into_any_element()
            });
        div()
            .id("studio")
            .track_focus(&self.focus)
            .role(Role::Application)
            .aria_label("Floe recording studio")
            .size_full()
            .overflow_y_scroll()
            .bg(rgb(INK))
            .text_color(rgb(PAPER))
            .font_family(if cfg!(windows) {
                "Segoe UI"
            } else if cfg!(target_os = "macos") {
                ".AppleSystemUIFont"
            } else {
                "DejaVu Sans"
            })
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.is_held {
                    return;
                }
                match e.keystroke.key.as_str() {
                    "r" if !e.keystroke.modifiers.modified() && floe_capture::supported() => {
                        s.toggle(cx)
                    }
                    "p" if !s.takes_page && !e.keystroke.modifiers.modified() => {
                        s.request_review(w, cx)
                    }
                    "e" if !e.keystroke.modifiers.modified() => s.render_take(cx),
                    "left" if !s.takes_page && !e.keystroke.modifiers.modified() => {
                        s.select((s.selected + s.presets.len() - 1) % s.presets.len(), cx)
                    }
                    "right" if !s.takes_page && !e.keystroke.modifiers.modified() => {
                        s.select((s.selected + 1) % s.presets.len(), cx)
                    }
                    "tab"
                        if !e.keystroke.modifiers.control
                            && !e.keystroke.modifiers.alt
                            && !e.keystroke.modifiers.platform =>
                    {
                        if e.keystroke.modifiers.shift {
                            w.focus_prev(cx)
                        } else {
                            w.focus_next(cx)
                        }
                    }
                    _ => {}
                }
            }))
            .child(
                col()
                    .p(px(24.))
                    .gap_4()
                    .child(header)
                    .child(rule())
                    .child(
                        row()
                            .justify_between()
                            .child(typo(
                                if self.takes_page {
                                    "Take library"
                                } else {
                                    "Capture studio"
                                },
                                32.,
                                PAPER,
                                FontWeight::BOLD,
                            ))
                            .child(nav),
                    )
                    .child(content_area)
                    .child(rule())
                    .child(foot),
            )
    }
}
