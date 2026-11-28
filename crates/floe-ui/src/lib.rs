//! Native Floe studio. Commands stay visible while the work area reflows and scrolls.
mod design;
mod inspector;
mod layout;
mod review;
mod session;
mod stage;
use design::*;
use floe_capture::{Recording, State};
use floe_core::{Scene, ScenePreset, Smoothing};
use gpui::{prelude::*, *};
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};

#[derive(Default)]
struct Notice {
    text: String,
    error: bool,
}
impl Notice {
    fn info(msg: impl Into<String>) -> Self {
        Self {
            text: msg.into(),
            error: false,
        }
    }
    fn error(msg: impl Into<String>) -> Self {
        Self {
            text: msg.into(),
            error: true,
        }
    }
}
pub struct Studio {
    focus: FocusHandle,
    font: &'static str,
    presets: Vec<ScenePreset>,
    selected: usize,
    zoom: bool,
    smooth: bool,
    poster: Option<(usize, Arc<RenderImage>)>,
    thumbs: Vec<Arc<RenderImage>>,
    rec: Option<Recording>,
    takes: Vec<PathBuf>,
    take: Option<PathBuf>,
    output: Option<PathBuf>,
    exporting: bool,
    message: Notice,
    takes_page: bool,
    loading_review: bool,
    review: Option<review::ReviewImage>,
}
fn takes() -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(floe_capture::library()?) {
        Ok(it) => it,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut v = Vec::new();
    for e in entries {
        let p = e?.path();
        if p.join("take.json").is_file() {
            v.push(p);
        }
    }
    v.sort_unstable_by(|a, b| b.cmp(a));
    Ok(v)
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
            .map(|p| design::image(&p.scene, 208, 96))
            .collect();
        let font = if cfg!(windows) {
            "Segoe UI"
        } else if cfg!(target_os = "macos") {
            ".SystemUIFont"
        } else if cx
            .text_system()
            .all_font_names()
            .iter()
            .any(|f| f == "Inter")
        {
            "Inter"
        } else {
            ".SystemUIFont"
        };
        let weak = cx.weak_entity();
        w.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |s, cx| {
                if s.busy() {
                    if let Some(r) = &s.rec {
                        r.stop();
                    }
                    s.message = Notice::info(
                        "Finishing your work. Close the window again after it is saved.",
                    );
                    cx.notify();
                    false
                } else {
                    true
                }
            })
            .unwrap_or(true)
        });
        let mut studio = Self {
            focus,
            font,
            presets,
            selected: 0,
            zoom: true,
            smooth: true,
            poster: None,
            thumbs,
            rec: None,
            takes: vec![],
            take: None,
            output: None,
            exporting: false,
            message: Notice::default(),
            takes_page: false,
            loading_review: false,
            review: None,
        };
        studio.refresh_takes();
        studio
    }
    fn refresh_takes(&mut self) {
        match takes() {
            Ok(paths) => {
                if !self.take.as_ref().is_some_and(|p| paths.contains(p)) {
                    self.take = paths.first().cloned();
                    self.output = None;
                }
                self.takes = paths;
            }
            Err(e) => self.message = Notice::error(format!("Could not read the take library: {e}")),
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
        if !self.busy() {
            self.selected = i;
            cx.notify();
        }
    }
    fn nav(&self, library: bool, cx: &Context<Self>) -> Stateful<Div> {
        let active = self.takes_page == library;
        let name = if library { "Takes" } else { "Studio" };
        interactive(if library { "takes-tab" } else { "studio-tab" }, name)
            .role(Role::Tab)
            .aria_selected(active)
            .relative()
            .flex()
            .items_center()
            .gap(px(6.))
            .h(px(40.))
            .px(px(10.))
            .rounded(px(4.))
            .hover(|s| s.bg(rgb(RAISED)))
            .child(text(
                name,
                13.,
                if active { TEXT } else { MUTED },
                FontWeight::SEMIBOLD,
            ))
            .when(library, |e| {
                e.child(
                    mono(self.takes.len().to_string(), 10., MUTED)
                        .px(px(5.))
                        .rounded(px(3.))
                        .bg(rgb(RAISED)),
                )
            })
            .when(active, |e| {
                e.child(
                    div()
                        .absolute()
                        .bottom(px(1.))
                        .left(px(10.))
                        .w(px(18.))
                        .h(px(2.))
                        .rounded_full()
                        .bg(rgb(ACCENT)),
                )
            })
            .on_click(cx.listener(move |s, _, _, cx| {
                s.takes_page = library;
                if library && !s.busy() {
                    s.refresh_takes();
                }
                cx.notify()
            }))
    }
    fn header(&self, layout: layout::Layout, cx: &Context<Self>) -> Div {
        let state = self.rec.as_ref().map(|r| r.status());
        let (status, cmd, color, enabled) = match state {
            Some(State::Starting) => ("Starting…".into(), "Cancel start", HOT, true),
            Some(State::Recording(t)) => {
                (clock(t.elapsed().as_secs()), "Stop recording", HOT, true)
            }
            Some(State::Finalizing | State::Saved(_) | State::Error(_)) => {
                ("Finalizing".into(), "Saving take…", HOT, false)
            }
            None if self.exporting => ("Exporting".into(), "Start recording", ACCENT, false),
            None if !floe_capture::supported() => {
                ("Preview only".into(), "Capture unavailable", QUIET, false)
            }
            None => ("Ready".into(), "Start recording", ACCENT, true),
        };
        let capturing = self.rec.is_some();
        let primary = if enabled {
            interactive("record", cmd)
                .aria_keyshortcuts("R")
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(34.))
                .px(px(12.))
                .rounded(px(6.))
                .bg(rgb(color))
                .hover(move |s| s.bg(rgb(if capturing { 0xffc8b8 } else { 0xc6f2e9 })))
                .active(move |s| s.bg(rgb(if capturing { 0xe79783 } else { 0x87c7bb })))
                .child(
                    div()
                        .size(px(8.))
                        .rounded(px(if capturing { 1. } else { 4. }))
                        .bg(rgb(ON_ACCENT)),
                )
                .child(text(cmd, 13., ON_ACCENT, FontWeight::SEMIBOLD))
                .when(!layout.stacked, |e| {
                    e.child(
                        mono("R", 10., ON_ACCENT)
                            .px(px(4.))
                            .rounded(px(3.))
                            .border_1()
                            .border_color(rgb(0x719f96)),
                    )
                })
                .on_click(cx.listener(|s, _, _, cx| s.toggle(cx)))
                .into_any_element()
        } else {
            inactive(cmd).into_any_element()
        };
        row()
            .w_full()
            .h(px(58.))
            .px(px(layout.pad))
            .flex_none()
            .justify_between()
            .bg(rgb(BAR))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .gap(px(if layout.stacked { 10. } else { 20. }))
                    .child(
                        row()
                            .gap(px(7.))
                            .child(icon(Icon::Logo, 25., ACCENT))
                            .child(text("Floe", 24., TEXT, FontWeight::SEMIBOLD)),
                    )
                    .child(div().w(px(1.)).h(px(19.)).bg(rgb(LINE)))
                    .child(
                        row()
                            .id("workspace-tabs")
                            .role(Role::TabList)
                            .aria_label("Workspace")
                            .gap(px(3.))
                            .child(self.nav(false, cx))
                            .child(self.nav(true, cx)),
                    ),
            )
            .child(
                row()
                    .gap(px(if layout.stacked { 8. } else { 16. }))
                    .when(!layout.stacked || capturing || self.exporting, |el| {
                        el.child(
                            row()
                                .gap(px(7.))
                                .child(dot(color, 6.))
                                .child(mono(status, 11., MUTED)),
                        )
                    })
                    .child(primary),
            )
    }
    fn library_view(&self, width: f32, cx: &Context<Self>) -> Div {
        let mut view = col().w(px(width)).gap(px(14.)).child(title("Take library"));
        if self.takes.is_empty() {
            return view.child(
                panel()
                    .items_center()
                    .justify_center()
                    .min_h(px(214.))
                    .p(px(20.))
                    .gap(px(8.))
                    .child(icon(Icon::Folder, 28., ACCENT))
                    .child(label("No saved takes"))
                    .child(body(if floe_capture::supported() {
                        "Start a recording. When you stop, the take will appear here."
                    } else {
                        "Open Floe in a supported capture session to record a take."
                    })),
            );
        }
        view = view.child(body(
            "Select a take to preview in Studio or export with the current scene.",
        ));
        let mut list = panel();
        for (i, p) in self.takes.iter().enumerate() {
            let selected = self.take.as_ref() == Some(p);
            let path = p.clone();
            let line = row()
                .w_full()
                .min_h(px(49.))
                .gap(px(10.))
                .px(px(14.))
                .justify_between()
                .border_1()
                .border_color(transparent_black())
                .bg(rgb(if selected { TINT } else { PANEL }))
                .child(
                    row()
                        .min_w(px(0.))
                        .gap(px(10.))
                        .child(icon(
                            Icon::Folder,
                            16.,
                            if selected { ACCENT } else { QUIET },
                        ))
                        .child(mono(name(p), 12., TEXT).truncate()),
                )
                .when(selected, |e| {
                    e.child(
                        row()
                            .gap(px(5.))
                            .child(icon(Icon::Check, 13., ACCENT))
                            .child(text("Selected", 11., ACCENT, FontWeight::MEDIUM)),
                    )
                });
            if i > 0 {
                list = list.child(rule());
            }
            list = if self.busy() {
                list.child(line)
            } else {
                list.child(
                    line.id(("take", i))
                        .role(Role::RadioButton)
                        .aria_label(name(p))
                        .aria_toggled(selected.into())
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .hover(|s| s.border_color(rgb(QUIET)))
                        .focus_visible(|s| s.border_color(rgb(TEXT)))
                        .on_click(cx.listener(move |s, _, _, cx| {
                            if !s.busy() && s.take.as_ref() != Some(&path) {
                                s.take = Some(path.clone());
                                s.output = None;
                                s.message = Notice::info(
                                    "Take selected. Preview it in Studio or export an MP4.",
                                );
                                cx.notify();
                            }
                        })),
                )
            };
        }
        view.child(list)
    }
    fn statusbar(&self, l: layout::Layout, cx: &Context<Self>) -> Div {
        let msg = if !self.message.text.is_empty() {
            self.message.text.as_str()
        } else if self.rec.is_some() {
            "Capturing the full desktop. Stop to save your take."
        } else if !floe_capture::supported() {
            "Preview only · Desktop capture is unavailable in this session."
        } else if self.take.is_some() {
            "Selected take is ready for preview or export."
        } else {
            "Takes are saved on this device."
        };
        let fg = if self.message.error { HOT } else { MUTED };
        row()
            .w_full()
            .flex_none()
            .gap(px(12.))
            .px(px(l.pad))
            .py(px(7.))
            .min_h(px(36.))
            .bg(rgb(BAR))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .gap(px(7.))
                    .flex_1()
                    .min_w(px(0.))
                    .child(if self.message.error {
                        text("Error", 12., HOT, FontWeight::SEMIBOLD).into_any_element()
                    } else {
                        icon(Icon::Folder, 14., QUIET).into_any_element()
                    })
                    .child(
                        text(msg.to_string(), 12., fg, FontWeight::NORMAL)
                            .flex_1()
                            .min_w(px(0.)),
                    ),
            )
            .when(self.take.is_some() || self.output.is_some(), |e| {
                e.child(
                    button(
                        "reveal",
                        if self.output.is_some() {
                            "Show export"
                        } else {
                            "Show source"
                        },
                    )
                    .on_click(cx.listener(|s, _, _, cx| s.reveal(cx))),
                )
            })
            .when(self.take.is_none() && !l.stacked && !self.takes_page, |e| {
                e.child(mono("← →   Change scene", 10., QUIET))
            })
    }
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = w.viewport_size();
        let l = layout::Layout::new(size.width.into(), size.height.into());
        let main = if self.takes_page {
            self.library_view(l.main, cx)
        } else {
            self.studio_view(l, w, cx)
        };
        let body = if l.stacked {
            col()
        } else {
            div().flex().flex_row().items_start()
        }
        .w(px(l.content))
        .gap(px(l.gap))
        .py(px(if l.stacked { 16. } else { 22. }))
        .child(main)
        .child(self.inspector(cx).w(px(l.inspector)).flex_none());
        col()
            .id("studio")
            .role(Role::Application)
            .aria_label("Floe recording studio")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(rgb(SHELL))
            .text_color(rgb(TEXT))
            .font_family(self.font)
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                if e.is_held {
                    return;
                }
                if e.keystroke.key == "tab"
                    && !e.keystroke.modifiers.control
                    && !e.keystroke.modifiers.alt
                    && !e.keystroke.modifiers.platform
                {
                    if e.keystroke.modifiers.shift {
                        w.focus_prev(cx)
                    } else {
                        w.focus_next(cx)
                    }
                    return;
                }
                if e.keystroke.modifiers.modified() {
                    return;
                }
                match e.keystroke.key.as_str() {
                    "r" if floe_capture::supported() => s.toggle(cx),
                    "p" if !s.takes_page => s.request_review(w, cx),
                    "e" if s.take.is_some() => s.render_take(cx),
                    "left" if !s.takes_page => {
                        s.select((s.selected + s.presets.len() - 1) % s.presets.len(), cx)
                    }
                    "right" if !s.takes_page => s.select((s.selected + 1) % s.presets.len(), cx),
                    _ => {}
                }
            }))
            .child(self.header(l, cx))
            .child(
                div()
                    .id(if self.takes_page {
                        "library-scroll"
                    } else {
                        "studio-scroll"
                    })
                    .flex_1()
                    .min_h(px(0.))
                    .overflow_y_scroll()
                    .child(div().flex().w_full().justify_center().child(body)),
            )
            .child(self.statusbar(l, cx))
    }
}
