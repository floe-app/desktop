//! Native, local recording desk. The command strip never joins the scroll surface.
mod design;
mod focus;
mod inspector;
mod layout;
mod review;
mod session;
mod settings_panel;
mod stage;
use design::*;
use floe_capture::{Recording, Settings, State};
use floe_core::{Scene, Smoothing};
use gpui::{
    component::{
        Disableable, Sizable, WindowExt,
        button::{Button, ButtonVariants},
    },
    prelude::*,
    *,
};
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
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Starting,
    Recording,
    Saving,
}
struct Elapsed(u64);
impl Render for Elapsed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        mono(format!("{:02}:{:02}", self.0 / 60, self.0 % 60), 13., HOT)
    }
}
pub struct Studio {
    focus: FocusHandle,
    font: &'static str,
    mark: Arc<RenderImage>,
    supported: bool,
    settings: Settings,
    zoom: bool,
    smooth: bool,
    rec: Option<Recording>,
    phase: Option<Phase>,
    elapsed: Entity<Elapsed>,
    takes: Vec<PathBuf>,
    take: Option<PathBuf>,
    output: Option<PathBuf>,
    exporting: bool,
    message: Notice,
    reading: bool,
    review: Option<review::ReviewImage>,
    desk: Entity<Desk>,
    scroll: ScrollHandle,
}
/// In capture mode this subtree is cached. It neither reads the clock nor allocates images.
struct Desk(WeakEntity<Studio>);
impl Render for Desk {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = w.viewport_size();
        let l = layout::Layout::new(size.width.into(), size.height.into());
        self.0
            .update(cx, |s, cx| s.workspace(l, cx))
            .unwrap_or_else(|_| div().id("closed"))
    }
}
/// Interface font: the platform face, or Inter on Linux when it is installed.
fn ui_font(cx: &App) -> &'static str {
    if cfg!(windows) {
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
    }
}
/// Install the Floe theme. Call after `gpui::init` and before opening the studio.
pub fn init(cx: &mut App) {
    install_theme(ui_font(cx), cx);
}
fn takes(settings: &Settings) -> io::Result<Vec<PathBuf>> {
    let entries = match fs::read_dir(settings.library()?) {
        Ok(it) => it,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e),
    };
    let mut v = Vec::new();
    for e in entries {
        let p = e?.path();
        if p.join("take.json").is_file() {
            v.push(p)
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
impl Studio {
    pub fn new(w: &mut Window, cx: &mut Context<Self>) -> Self {
        let focus = cx.focus_handle();
        w.focus(&focus, cx);
        // While a worker owns its input, its originating control is disabled
        // and leaves the focus tree. Keep Tab traversal alive in the desk.
        cx.on_focus_lost(w, |s, w, cx| w.focus(&s.focus, cx))
            .detach();
        let font = ui_font(cx);
        let weak = cx.weak_entity();
        let desk = cx.new(|_| Desk(weak.clone()));
        w.on_window_should_close(cx, move |_, cx| {
            weak.update(cx, |s, cx| {
                if s.rec.is_some() || s.exporting {
                    s.stop();
                    s.message = Notice::info("Finishing your work. Close again once it is saved.");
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
            mark: mark(),
            supported: floe_capture::supported(),
            settings: Settings::load(),
            zoom: true,
            smooth: true,
            rec: None,
            phase: None,
            elapsed: cx.new(|_| Elapsed(0)),
            takes: vec![],
            take: None,
            output: None,
            exporting: false,
            message: Notice::default(),
            reading: false,
            review: None,
            desk,
            scroll: ScrollHandle::new(),
        };
        studio.refresh_takes();
        studio
    }
    fn refresh_takes(&mut self) {
        match takes(&self.settings) {
            Ok(paths) => {
                if !self.take.as_ref().is_some_and(|p| paths.contains(p)) {
                    self.take = paths.first().cloned();
                    self.output = None
                }
                self.takes = paths
            }
            Err(e) => self.message = Notice::error(format!("Cannot read take library: {e}")),
        }
    }
    /// Adopt settings saved by the settings screen.
    fn apply_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        let library_changed = settings.library().ok() != self.settings.library().ok();
        self.settings = settings;
        if library_changed {
            self.take = None;
            self.output = None;
            self.refresh_takes();
        }
        cx.notify();
    }
    fn open_settings(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy() {
            return;
        }
        let studio = cx.weak_entity();
        let settings = self.settings.clone();
        let panel = cx.new(|cx| settings_panel::SettingsPanel::new(studio, settings, w, cx));
        w.open_dialog(cx, move |dialog, _, _| {
            dialog
                .title("Settings")
                .w(px(540.))
                .child(panel.clone())
                .footer(
                    row().w_full().justify_end().child(
                        Button::new("settings-done")
                            .primary()
                            .label("Done")
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    ),
                )
        });
    }
    fn scene(&self) -> Scene {
        let mut s = Scene::default();
        s.zoom.enabled = self.zoom;
        s.cursor.smoothing = if self.smooth {
            Smoothing::Smooth
        } else {
            Smoothing::Off
        };
        s
    }
    fn busy(&self) -> bool {
        self.rec.is_some() || self.exporting || self.reading
    }
    fn header(&self, l: layout::Layout, cx: &Context<Self>) -> Div {
        let recording = self.phase.is_some();
        let (state, cmd, enabled) = match self.phase {
            Some(Phase::Starting) => ("Starting", "Cancel", true),
            Some(Phase::Recording) => ("Recording", "Stop", true),
            Some(Phase::Saving) => ("Finishing", "Saving…", false),
            None if self.exporting => ("Exporting", "Record", false),
            None if self.reading => ("Reading frame", "Record", false),
            None if !self.supported => ("Review only", "Record", false),
            None => ("Ready", "Record", true),
        };
        let label = if recording {
            if self.phase == Some(Phase::Starting) {
                "Cancel recording start"
            } else {
                "Stop recording"
            }
        } else {
            "Start recording"
        };
        let record = Button::new("record")
            .label(cmd)
            .accessibility_label(label)
            .tooltip(format!("{label} (R)"))
            .map(|b| if recording { b.danger() } else { b.primary() })
            .disabled(!enabled)
            .w(px(108.))
            .on_click(cx.listener(|s, _, w, cx| s.toggle(w, cx)));
        let settings = Button::new("settings")
            .outline()
            .label("Settings")
            .tooltip("Resolution, frame rate, quality, microphone and output folder")
            .disabled(self.busy())
            .on_click(cx.listener(|s, _, w, cx| s.open_settings(w, cx)));
        row()
            .w_full()
            .h(px(64.))
            .flex_none()
            .px(px(l.pad))
            .justify_between()
            .bg(rgb(SHELL))
            .border_b_1()
            .border_color(rgb(LINE))
            .child(
                row()
                    .gap(px(10.))
                    .child(img(self.mark.clone()).size(px(32.)))
                    .child(text("Floe", 24., TEXT, FontWeight::SEMIBOLD))
                    .when(!l.compact, |e| {
                        e.child(div().mx(px(5.)).w(px(1.)).h(px(18.)).bg(rgb(LINE)))
                            .child(text("Capture studio", 14., MUTED, FontWeight::MEDIUM))
                    }),
            )
            .child(
                row()
                    .gap(px(if l.compact { 10. } else { 18. }))
                    .child(
                        row()
                            .gap(px(7.))
                            .child(dot(if recording { HOT } else { QUIET }, 6.))
                            .when(self.phase != Some(Phase::Recording) || !l.compact, |el| {
                                el.child(text(state, 12., MUTED, FontWeight::MEDIUM))
                            })
                            .when(self.phase == Some(Phase::Recording), |el| {
                                el.child(self.elapsed.clone())
                            }),
                    )
                    .child(settings)
                    .child(record),
            )
    }
    fn workspace(&self, l: layout::Layout, cx: &Context<Self>) -> Stateful<Div> {
        let main = col()
            .w(px(l.main))
            .flex_none()
            .gap(px(22.))
            .child(self.monitor(l, cx))
            .child(self.library_view(cx));
        let work = if l.stacked {
            col()
        } else {
            div().flex().flex_row().items_start()
        };
        div()
            .id("desk-scroll")
            .track_scroll(&self.scroll)
            .size_full()
            .overflow_y_scroll()
            .child(
                div().w_full().flex().justify_center().child(
                    work.w(px(l.content))
                        .gap(px(l.gap))
                        .py(px(if l.compact { 18. } else { 24. }))
                        .child(main)
                        .child(self.inspector(cx).w(px(l.rail)).flex_none()),
                ),
            )
    }
    fn statusbar(&self, l: layout::Layout, cx: &Context<Self>) -> Div {
        let msg = if !self.message.text.is_empty() {
            &self.message.text
        } else if self.phase == Some(Phase::Saving) {
            "Saving the take…"
        } else if self.rec.is_some() {
            "Capturing your desktop. Stop to save the take."
        } else if !self.supported {
            "Capture unavailable in this session. Saved takes can still be reviewed."
        } else {
            "Takes stay on this device."
        };
        row()
            .w_full()
            .min_h(px(40.))
            .py(px(5.))
            .flex_none()
            .px(px(l.pad))
            .gap(px(10.))
            .bg(rgb(SHELL))
            .border_t_1()
            .border_color(rgb(LINE))
            .child(icon(
                Icon::Folder,
                15.,
                if self.message.error { HOT } else { QUIET },
            ))
            .child(
                text(
                    msg.to_string(),
                    12.,
                    if self.message.error { HOT } else { MUTED },
                    FontWeight::NORMAL,
                )
                .min_w(px(0.))
                .flex_1(),
            )
            .when(self.take.is_some() && !self.busy(), |e| {
                e.child(
                    Button::new("reveal")
                        .ghost()
                        .small()
                        .label(if self.output.is_some() {
                            "Show export"
                        } else {
                            "Show source"
                        })
                        .on_click(cx.listener(|s, _, _, cx| s.reveal(cx))),
                )
            })
    }
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let size = w.viewport_size();
        let l = layout::Layout::new(size.width.into(), size.height.into());
        let desk = if self.rec.is_some() {
            self.desk
                .clone()
                .cached(StyleRefinement::default().size_full())
                .into_any_element()
        } else {
            self.workspace(l, cx).into_any_element()
        };
        col()
            .id("studio")
            .role(Role::Application)
            .aria_label("Floe capture studio")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(rgb(SHELL))
            .text_color(rgb(TEXT))
            .font_family(self.font)
            // Local transport keys; held keys must never start/stop multiple takes.
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let k = &e.keystroke;
                if k.key == "tab"
                    && !k.modifiers.control
                    && !k.modifiers.alt
                    && !k.modifiers.platform
                    && !k.modifiers.function
                {
                    if k.modifiers.shift {
                        w.focus_prev(cx)
                    } else {
                        w.focus_next(cx)
                    }
                    cx.stop_propagation();
                    return;
                }
                if e.is_held || k.modifiers.modified() || w.has_active_dialog(cx) {
                    return;
                }
                match k.key.as_str() {
                    "r" if s.supported => s.toggle(w, cx),
                    "p" => s.request_review(w, cx),
                    "e" => s.render_take(cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(self.header(l, cx))
            .child(div().flex_1().min_h(px(0.)).w_full().child(desk))
            .child(self.statusbar(l, cx))
    }
}
