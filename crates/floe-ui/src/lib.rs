//! Native, local recording studio. The top bar and the timeline never scroll.
mod assets;
mod components;
mod cut_edit;
mod design;
mod export_panel;
mod focus;
mod history;
mod inspector;
mod layout;
mod library;
mod look;
mod player;
mod playhead;
mod requirements;
mod review;
mod saves;
mod session;
mod settings_panel;
mod stage;
mod still;
mod timeline;
mod ui;
mod zoom_edit;
pub use assets::Assets;
use components::{Button, IconButton, Kind};
use design::*;
use floe_capture::{Recording, Settings, State};
use floe_core::Scene;
use gpui::assets::IconName;
use gpui::component::{Sizable as _, progress::Progress};
use gpui::{component::WindowExt, prelude::*, *};
pub use layout::min_window;
use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Arc,
    time::Duration,
};
use ui::*;

#[derive(Clone, Copy, Default, PartialEq)]
enum Level {
    #[default]
    Info,
    Warning,
    Error,
}
/// The one message, shown as a toast over the frame. It reports events; state the
/// window already shows is never narrated here. Information fades after a few
/// seconds and warnings after a few more; errors stay until dismissed or replaced.
struct Notice {
    text: String,
    level: Level,
    since: std::time::Instant,
}
impl Default for Notice {
    fn default() -> Self {
        Self::new("", Level::Info)
    }
}
impl Notice {
    fn new(text: impl Into<String>, level: Level) -> Self {
        Self {
            text: text.into(),
            level,
            since: std::time::Instant::now(),
        }
    }
    /// How long the toast has left on screen; `None` while it stays until replaced.
    fn left(&self) -> Option<std::time::Duration> {
        let life = match self.level {
            Level::Info => std::time::Duration::from_secs(4),
            Level::Warning => std::time::Duration::from_secs(8),
            Level::Error => return None,
        };
        Some(life.saturating_sub(self.since.elapsed()))
    }
    fn visible(&self) -> bool {
        !self.text.is_empty() && self.left() != Some(std::time::Duration::ZERO)
    }
    fn info(text: impl Into<String>) -> Self {
        Self::new(text, Level::Info)
    }
    fn warning(text: impl Into<String>) -> Self {
        Self::new(text, Level::Warning)
    }
    fn error(text: impl Into<String>) -> Self {
        Self::new(text, Level::Error)
    }
}
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    Starting,
    Recording,
    Saving,
}
/// What the studio is doing. There is one activity at a time: each one disables the
/// controls that would start another.
enum Activity {
    Idle,
    /// A recording, with the phase last polled from it.
    Recording(Recording, Phase),
    Exporting,
}
/// The elapsed time is its own view: a tick repaints these digits and nothing else.
struct Elapsed(u64);
impl Render for Elapsed {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let time = library::clock(self.0);
        div()
            .id("elapsed")
            .role(Role::Timer)
            .aria_label(format!("Recording, {time}"))
            .child(mono(time, font::BODY, Tone::Record))
    }
}
pub struct Studio {
    focus: FocusHandle,
    font: &'static str,
    /// Why this session cannot record, judged from its environment at start.
    session_problem: Option<floe_capture::Problem>,
    /// What FFmpeg lacks, from the last check in the background.
    tool_problem: Option<floe_capture::Problem>,
    /// FFmpeg is being checked.
    checking_tools: bool,
    /// FFmpeg has been checked once, so the empty frame may invite a recording.
    tools_checked: bool,
    settings: Settings,
    settings_writes: still::Latest<Settings>,
    settings_error: Option<String>,
    /// The look of the selected take, as saved in it.
    scene: Scene,
    /// The take the look, playhead and still were opened for.
    opened: Option<PathBuf>,
    look: look::Look,
    /// Where in the selected take the still is taken.
    playhead: Option<playhead::Playhead>,
    /// The timeline's laid-out bounds, to map a drag on it to a time.
    track: Option<Bounds<Pixels>>,
    /// The mouse is held on the timeline.
    scrubbing: bool,
    /// The end of the kept span a drag on the clip moves.
    trimming: Option<timeline::TrimEdge>,
    /// The one decoder behind the still.
    reader: still::Latest<review::Ask>,
    /// The still is wanted on screen: set once a take's frame is first asked for.
    still_on: bool,
    /// Physical pixels the frame area offers the still, so it is decoded at the size
    /// it is shown.
    still_size: (u32, u32),
    /// Window scale the still was sized for, so it is drawn one image pixel per
    /// screen pixel.
    still_scale: f32,
    /// The open take's zoom segments, as export plans them from its clicks or edits.
    zooms: Vec<floe_core::ZoomSegment>,
    /// The zoom segment currently selected on the timeline for editing.
    selected_zoom: Option<u64>,
    /// Active drag (move or edge resize) on a timeline zoom segment.
    zoom_drag: Option<zoom_edit::ZoomDrag>,
    /// Pointer time hovering over the zoom lane, for the single ScreenStudio `+` ghost.
    zoom_hover_t: Option<f64>,
    /// Whether the Scissors cut tool is armed on the timeline.
    cut_mode: bool,
    /// First click timestamp during a two-click fragment cut (`None` until clicked).
    cut_pending_start: Option<f64>,
    /// Active drag-to-cut selection or cut-gap edge resize on the clip lane.
    cut_drag: Option<cut_edit::CutDrag>,
    /// Pointer time hovering over the clip lane while Cut mode is armed.
    clip_hover_t: Option<f64>,
    /// Slider state for the currently selected zoom segment's magnification.
    selected_zoom_slider: Entity<gpui::component::slider::SliderState>,
    /// Horizontal magnification of the timeline tracks (`1.0..=8.0`).
    timeline_zoom: f32,
    /// Slider state for the transport bar's horizontal timeline zoom control.
    timeline_zoom_slider: Entity<gpui::component::slider::SliderState>,
    /// Horizontal scroll offset of the zoomed timeline in logical pixels (`0..=max`).
    timeline_scroll_x: f32,
    /// Laid-out bounds of the timeline scroll viewport (used for panning and
    /// cursor-anchored Ctrl+Scroll zooming).
    timeline_viewport: Option<Bounds<Pixels>>,
    /// Active drag panning the zoomed timeline (via the scrollbar thumb or middle mouse).
    timeline_pan: Option<timeline::TimelinePan>,
    /// The inspector page on screen.
    page: inspector::Page,
    /// Counts page switches while open, driving the directional crossfade.
    page_transition: u64,
    /// Direction of the last page switch (+1 moving down the rail, -1 moving up).
    page_direction: f32,
    /// In-flight fold or unfold of the inspector panel.
    inspector_motion: Option<inspector::PanelMotion>,
    /// Settles `inspector_motion` and triggers one final still read at the end width.
    inspector_timer: Option<Task<()>>,
    /// Counts inspector fold/unfold transitions so GPUI restarts each animation cleanly.
    inspector_folds: u64,
    /// The open take's pointer track and length, read once when it opens, so zooms
    /// are planned again in memory whenever the look changes.
    pointer: Option<(floe_core::CursorTrack, f64)>,
    /// The selected take is being read in the background; its look cannot change or
    /// export until it arrives.
    opening: bool,
    /// Numbers the take reads, so only the newest one applies.
    reads: still::Newest,
    /// Window scale the take thumbnails were read for.
    thumb_scale: f32,
    /// Laid-out width of the timeline lanes in pixels, for which blocks fit a label.
    lane_px: f32,
    /// The take playing, if it is.
    play: Option<player::Play>,
    /// Playback runs started, so a tick of a replaced run stops itself.
    plays: u64,
    /// Frames playback has put on screen, so a still asked for before the last of them
    /// does not land over it.
    played: u64,
    /// Playback paused for a drag on the timeline, to carry on when it ends.
    resume_after_scrub: bool,
    /// The take list is shown beside the frame. Ctrl/Cmd+B folds it.
    takes_open: bool,
    /// In-flight fold or unfold of the take list panel.
    takes_motion: Option<inspector::PanelMotion>,
    /// Settles `takes_motion` and triggers one final still read at the end width.
    takes_timer: Option<Task<()>>,
    /// Counts take list fold/unfold transitions so GPUI restarts each animation cleanly.
    takes_folds: u64,
    /// The inspector is shown beside the frame. Ctrl/Cmd+Alt+B folds it.
    inspector_open: bool,
    /// Progress of the running export, shared with the exporting thread.
    export_watch: Option<session::ExportWatch>,
    saves: saves::SceneSaves,
    /// Undo and redo for the open take's look and trim.
    history: history::History<Scene>,
    activity: Activity,
    elapsed: Entity<Elapsed>,
    takes: Vec<library::TakeEntry>,
    take: Option<PathBuf>,
    output: Option<PathBuf>,
    message: Notice,
    /// Wakes the window when the toast is due to fade.
    toast_timer: Option<Task<()>>,
    /// The takes folder could not be listed; a toast says why.
    unreadable: bool,
    review: Option<review::ReviewImage>,
    desk: Entity<Desk>,
    /// The take list's scroll position.
    scroll: ScrollHandle,
    show_focus: FocusHandle,
    export_focus: FocusHandle,
}
/// In capture mode this subtree is cached. It neither reads the clock nor allocates
/// images, and is drawn again only when the recording's phase changes.
struct Desk(WeakEntity<Studio>);
impl Render for Desk {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0
            .update(cx, |s, cx| s.workspace(cx))
            .unwrap_or_else(|_| div().id("closed"))
    }
}
/// Interface font: the platform face, or Inter on Linux when it is installed. On
/// Windows 11 that is Segoe UI Variable, whose Text optical size is drawn for small
/// interface type; Windows 10 has only Segoe UI.
fn ui_font(cx: &App) -> &'static str {
    let installed = |name: &str| cx.text_system().all_font_names().iter().any(|f| f == name);
    if cfg!(windows) {
        if installed("Segoe UI Variable Text") {
            "Segoe UI Variable Text"
        } else {
            "Segoe UI"
        }
    } else if cfg!(target_os = "macos") {
        ".SystemUIFont"
    } else if installed("Inter") {
        "Inter"
    } else {
        ".SystemUIFont"
    }
}
/// Install the Floe theme. Call after `gpui::init` and before opening the studio.
pub fn init(cx: &mut App) {
    // GPUI draws text in greyscale on Windows unless asked otherwise, which looks
    // softer than every other Windows app; ClearType-style subpixel text matches them.
    if cfg!(windows) {
        cx.set_text_rendering_mode(TextRenderingMode::Subpixel);
    }
    install_theme(ui_font(cx), cx);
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
                const DISCARD: &str = "Some changes were not saved. Close again to discard them.";
                let message = if s.recording().is_some() {
                    "Stopping the recording. Close again once the take is saved."
                } else if s.exporting() {
                    "Export in progress. Close again once it finishes."
                } else if s.saves.busy() || s.settings_writes.busy() {
                    "Saving changes. Close again once they are saved."
                } else if (s.saves.has_errors() || s.settings_error.is_some())
                    && s.message.text != DISCARD
                {
                    s.message = Notice::error(DISCARD);
                    cx.notify();
                    return false;
                } else {
                    return true;
                };
                s.stop(cx);
                s.message = Notice::info(message);
                cx.notify();
                false
            })
            .unwrap_or(true)
        });
        let mut studio = Self {
            focus,
            font,
            session_problem: floe_capture::session_problem(),
            tool_problem: None,
            checking_tools: false,
            tools_checked: false,
            settings: Settings::load(),
            settings_writes: Default::default(),
            settings_error: None,
            scene: Scene::default(),
            opened: None,
            look: look::Look::new(&Scene::default(), cx),
            playhead: None,
            track: None,
            scrubbing: false,
            trimming: None,
            reader: still::Latest::default(),
            still_on: false,
            still_size: (960, 540),
            still_scale: 1.,
            zooms: Vec::new(),
            selected_zoom: None,
            zoom_drag: None,
            zoom_hover_t: None,
            cut_mode: false,
            cut_pending_start: None,
            cut_drag: None,
            clip_hover_t: None,
            selected_zoom_slider: cx.new(|_| {
                gpui::component::slider::SliderState::new()
                    .min(floe_core::MIN_ZOOM_SCALE)
                    .max(floe_core::MAX_ZOOM_SCALE)
                    .step(0.25)
                    .default_value(2.0)
            }),
            timeline_zoom: 1.0,
            timeline_zoom_slider: cx.new(|_| {
                gpui::component::slider::SliderState::new()
                    .min(1.0)
                    .max(8.0)
                    .step(0.25)
                    .default_value(1.0)
            }),
            timeline_scroll_x: 0.,
            timeline_viewport: None,
            timeline_pan: None,
            page: inspector::Page::default(),
            page_transition: 0,
            page_direction: 1.,
            inspector_motion: None,
            inspector_timer: None,
            inspector_folds: 0,
            pointer: None,
            opening: false,
            reads: still::Newest::default(),
            lane_px: 0.,
            thumb_scale: 0.,
            play: None,
            plays: 0,
            played: 0,
            resume_after_scrub: false,
            takes_open: true,
            takes_motion: None,
            takes_timer: None,
            takes_folds: 0,
            inspector_open: true,
            export_watch: None,
            saves: Default::default(),
            history: history::History::new(Scene::default()),
            activity: Activity::Idle,
            elapsed: cx.new(|_| Elapsed(0)),
            takes: vec![],
            take: None,
            output: None,
            message: Notice::default(),
            toast_timer: None,
            unreadable: false,
            review: None,
            desk,
            scroll: ScrollHandle::new(),
            show_focus: cx.focus_handle(),
            export_focus: cx.focus_handle(),
        };
        studio.watch_look(w, cx);
        studio.refresh_takes(cx);
        studio.check_tools(cx);
        studio
    }
    /// Both dialogs share a file, so only one background writer may own it.
    fn write_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        let job = cx
            .background_executor()
            .spawn(async move { settings.save() });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |s, cx| {
                if let Some(next) = s.settings_writes.done() {
                    s.write_settings(next, cx);
                } else if let Err(error) = result {
                    let text = format!(
                        "Could not save settings. Changes apply only this session. {error}"
                    );
                    s.message = Notice::error(text.clone());
                    s.settings_error = Some(text);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Apply a choice now, keeping only the newest snapshot behind a slow write.
    fn apply_settings(&mut self, settings: Settings, cx: &mut Context<Self>) {
        let library_changed = settings.library != self.settings.library;
        self.settings_error = None;
        if let Some(next) = self.settings_writes.ask(settings.clone()) {
            self.write_settings(next, cx);
        }
        self.settings = settings;
        if library_changed {
            // A still from the old folder must not stay on screen without its take.
            if let Some(old) = self.review.take() {
                cx.drop_image(old.image, None)
            }
            self.take = None;
            self.output = None;
            self.refresh_takes(cx);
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
                .w(px(size::DIALOG))
                .child(panel.clone())
                .footer(
                    row().w_full().justify_end().child(
                        Button::new("settings-done", Kind::Primary, "Done")
                            .on_click(|_, w, cx| w.close_dialog(cx)),
                    ),
                )
        });
    }
    /// Clears every transient timeline drag, hover, pan and Cut-mode state so switching
    /// takes or starting a recording/export never leaves a stuck gesture behind.
    fn clear_timeline_interactions(&mut self) {
        self.scrubbing = false;
        self.resume_after_scrub = false;
        self.trimming = None;
        self.zoom_drag = None;
        self.zoom_hover_t = None;
        self.cut_mode = false;
        self.cut_pending_start = None;
        self.cut_drag = None;
        self.clip_hover_t = None;
        self.timeline_pan = None;
    }

    /// Do not clear a live gesture to open the dialog: release must record it first.
    fn editing_scene(&self) -> bool {
        self.trimming.is_some()
            || self.zoom_drag.is_some()
            || self.cut_drag.is_some()
            || !self.history.is_current(&self.scene)
    }

    /// The export dialog for the selected take. Playback stops, as an export would
    /// stop it; the dialog's Export waits for the take to finish opening. When the
    /// take already has an export like the one chosen, the main button shows that
    /// file instead of exporting again.
    fn open_export(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy()
            || self.editing_scene()
            || self.selected().is_none()
            || self.export_problem().is_some()
        {
            return;
        }
        self.pause(cx);
        self.clear_timeline_interactions();
        let studio = cx.entity();
        let settings = self.settings.clone();
        let ready = self.export_ready();
        let selected = self.take.clone().map(|take| (take, self.scene()));
        let panel =
            cx.new(|cx| export_panel::ExportPanel::new(&studio, settings, ready, selected, cx));
        w.open_dialog(cx, move |dialog, _, cx| {
            let (ready, found, format) = {
                let panel = panel.read(cx);
                (
                    panel.ready(cx) && !panel.checking(),
                    panel.found(),
                    panel.format(),
                )
            };
            let start = panel.clone();
            let enter = panel.clone();
            let action_label = if found {
                "Show file".to_owned()
            } else {
                format!("Export {}", format.label())
            };
            dialog
                .title("Export")
                .w(px(size::EXPORT_DIALOG))
                .child(panel.clone())
                // Enter does what the main button does.
                .on_ok(move |_, _, cx| enter.update(cx, |panel, cx| panel.confirm(cx)))
                .footer(
                    row()
                        .w_full()
                        .gap(px(space::S))
                        .child(div().flex_1().min_w_0().child(small(
                            if found {
                                "Already exported like this."
                            } else {
                                "Source recording is never modified."
                            },
                            Tone::TextMuted,
                        )))
                        .child(
                            Button::new("export-cancel", Kind::Ghost, "Cancel")
                                .on_click(|_, w, cx| w.close_dialog(cx)),
                        )
                        .child(
                            Button::new("export-start", Kind::Primary, action_label)
                                .width(size::EXPORT_ACTION)
                                .map(|b| {
                                    if found {
                                        b.icon(IconName::FolderOpen)
                                            .accessibility_label("Show the earlier export")
                                    } else {
                                        b.icon(IconName::Upload)
                                    }
                                })
                                .disabled(!ready)
                                .on_click(move |_, w, cx| {
                                    if start.update(cx, |panel, cx| panel.confirm(cx)) {
                                        w.close_dialog(cx)
                                    }
                                }),
                        ),
                )
        });
        cx.notify();
    }
    fn scene(&self) -> Scene {
        self.scene.clone()
    }
    fn busy(&self) -> bool {
        !matches!(self.activity, Activity::Idle)
    }
    fn recording(&self) -> Option<&Recording> {
        match &self.activity {
            Activity::Recording(r, _) => Some(r),
            _ => None,
        }
    }
    fn phase(&self) -> Option<Phase> {
        match self.activity {
            Activity::Recording(_, phase) => Some(phase),
            _ => None,
        }
    }
    fn exporting(&self) -> bool {
        matches!(self.activity, Activity::Exporting)
    }
    /// Three parts on one line. On the left the take list toggle and Show in folder;
    /// in the middle what is open, or the elapsed time of a recording; on the right
    /// the tools, Record and Export. The sides share the width, so the title stays
    /// centred on the window whatever the sides hold.
    fn top_bar(&self, cx: &Context<Self>) -> Div {
        let title = row()
            .flex_none()
            .max_w(relative(0.5))
            .min_w_0()
            .justify_center()
            .gap(px(space::S))
            .map(|el| {
                // The clock stands in for the title from the press to the saved take:
                // starting shows 0:00 and saving freezes the count, since the
                // selected take's name says nothing about the recording under way.
                if self.phase().is_some() {
                    el.child(record_mark()).child(self.elapsed.clone())
                } else if let Some(heading) = self.heading() {
                    el.child(text(heading, Tone::Text).min_w_0().truncate())
                } else {
                    el
                }
            });
        // The take list folds away so the frame gets its width; the inspector is
        // folded directly from its rail tabs or Ctrl+Alt+B.
        let (icon, tip) = if self.takes_open {
            (IconName::PanelLeftClose, "Hide the take list")
        } else {
            (IconName::PanelLeftOpen, "Show the take list")
        };
        let toggle = IconButton::new("takes-toggle", icon, tip)
            .keys("secondary-b")
            .on_click(cx.listener(|s, _, _, cx| s.fold(layout::Panel::Takes, cx)));
        let left = row()
            .flex_1()
            .min_w_0()
            .gap(px(space::XS))
            .child(toggle)
            .children(self.show_button(cx));
        let settings = IconButton::new("settings", IconName::Settings, "Settings")
            .keys("secondary-,")
            .disabled(self.busy())
            .on_click(cx.listener(|s, _, w, cx| s.open_settings(w, cx)));
        // Where capture is unavailable Record stays in place, disabled, and the
        // reason sits beside it, unless the frame area already explains it.
        let reason = self
            .recording_problem()
            .filter(|_| self.problem_in_frame().is_none())
            .map(|p| small(p.title(), Tone::TextMuted).min_w_0().truncate());
        let right = row()
            .flex_1()
            .min_w_0()
            .justify_end()
            .gap(px(space::XS))
            .children(self.history_buttons(cx))
            .child(settings)
            .children(reason.map(|r| r.ml(px(space::S))))
            .child(div().w(px(space::XS)).flex_none())
            .child(self.record_button(cx))
            .children(self.export_button(cx));
        row()
            .w_full()
            .h(px(size::TOP_BAR))
            .flex_none()
            .px(px(space::S))
            .gap(px(space::M))
            .child(left)
            .child(title)
            .child(right)
    }
    /// Record, which becomes Cancel, Stop and Saving… in the same place and width.
    /// Record is tinted red with a red dot, so it reads as the button that records
    /// without a second accent fill beside Export. While recording, Stop is solid red.
    fn record_button(&self, cx: &Context<Self>) -> Button {
        let saving = self.phase() == Some(Phase::Saving);
        let (label, tip, enabled) = match self.phase() {
            Some(Phase::Starting) => ("Cancel", "Cancel recording start", true),
            Some(Phase::Recording) => ("Stop", "Stop recording", true),
            Some(Phase::Saving) => ("Saving…", "Saving the take", false),
            None => (
                "Record",
                "Start recording",
                self.can_record() && !self.exporting(),
            ),
        };
        // Stop shows a square, the other states the dot; Saving… shows the spinner.
        let (kind, mark) = if self.phase() == Some(Phase::Recording) {
            let square = div()
                .size(px(size::DOT))
                .rounded(px(space::XXS))
                .bg(Tone::OnStop)
                .flex_none();
            (Kind::Stop, square)
        } else {
            (Kind::Record, record_mark())
        };
        let button = Button::new("record", kind, label)
            .mark(mark)
            .loading(saving)
            .disabled(!enabled && !saving)
            .width(size::RECORD)
            .on_click(cx.listener(|s, _, w, cx| s.toggle(w, cx)));
        match self.recording_problem() {
            // The reason beside it, or in the frame area, is the whole explanation:
            // no tooltip, no shortcut.
            Some(problem) => button.accessibility_label(format!("Record. {}", problem.title())),
            None => button
                .accessibility_label(tip)
                .tooltip(tip, enabled.then_some("r")),
        }
    }
    /// Whether either side panel is mid-fold, so still re-decoding waits for it to settle.
    fn panel_animating(&self) -> bool {
        self.takes_motion.is_some() || self.inspector_motion.is_some()
    }
    /// Fold `panel` away, or bring it back. While recording the desk is cached, so it
    /// is asked to draw again.
    fn fold(&mut self, panel: layout::Panel, cx: &mut Context<Self>) {
        if panel == layout::Panel::Inspector {
            // Unfolding plays the panel transition on its own, without stacking
            // an earlier page-switch crossfade on top of it.
            self.page_transition = 0;
        }
        let instant = self.recording().is_some() || cx.reduce_motion();
        let (open, motion, timer, folds) = match panel {
            layout::Panel::Takes => (
                &mut self.takes_open,
                &mut self.takes_motion,
                &mut self.takes_timer,
                &mut self.takes_folds,
            ),
            layout::Panel::Inspector => (
                &mut self.inspector_open,
                &mut self.inspector_motion,
                &mut self.inspector_timer,
                &mut self.inspector_folds,
            ),
        };
        if instant {
            *motion = None;
            *timer = None;
            *open = !*open;
        } else {
            let now = std::time::Instant::now();
            let from = motion.map_or(if *open { 1. } else { 0. }, |m| m.progress(now));
            *open = !*open;
            let to = if *open { 1. } else { 0. };
            *folds += 1;
            let next = inspector::PanelMotion::start(from, to, *folds, now);
            let wait = next.duration() + Duration::from_millis(16);
            *motion = Some(next);
            let clock = cx.background_executor().clone();
            *timer = Some(cx.spawn(async move |this, cx| {
                clock.timer(wait).await;
                this.update(cx, |s, cx| {
                    match panel {
                        layout::Panel::Takes => {
                            s.takes_motion = None;
                            s.takes_timer = None;
                        }
                        layout::Panel::Inspector => {
                            s.inspector_motion = None;
                            s.inspector_timer = None;
                        }
                    }
                    if s.still_on && !s.panel_animating() {
                        s.show_still(cx);
                    }
                    cx.notify();
                })
                .ok();
            }));
        }
        self.repaint_desk(cx);
        cx.notify();
    }
    /// The take list panel: a pinned header matching the inspector's over its
    /// scrollable list, wrapped in an animated slot while folding or unfolding.
    fn takes_slot(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let motion = self.takes_motion.filter(|_| self.recording().is_none());
        if !self.takes_open && motion.is_none() {
            return None;
        }
        let body = div()
            .id("takes-scroll")
            .track_scroll(&self.scroll)
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p(px(space::S))
            .child(self.take_list(cx));
        let card = panel()
            .overflow_hidden()
            .w(px(size::SIDEBAR))
            .h_full()
            .flex_none()
            .child(panel_header("Takes"))
            .child(body);
        match motion {
            Some(motion) => Some(
                row()
                    .h_full()
                    .flex_none()
                    .justify_end()
                    .overflow_hidden()
                    .child(card)
                    .with_animation(
                        ("takes-fold", motion.generation),
                        Animation::new(motion.duration()).with_easing(ease_out_quint()),
                        move |el, t| {
                            let p = motion.at(t);
                            el.w(px(size::SIDEBAR * p)).opacity(p)
                        },
                    )
                    .into_any_element(),
            ),
            None => Some(card.into_any_element()),
        }
    }
    /// The take list, the frame with the transport row under it, the rail and the
    /// inspector, side by side on the window's own ground; the timeline runs across
    /// the whole window below them. A folded panel leaves its width to the frame; the
    /// rail stays, so its tabs can bring the inspector back.
    fn workspace(&self, cx: &Context<Self>) -> Stateful<Div> {
        let preview = col()
            .flex_1()
            .min_w_0()
            .h_full()
            .relative()
            .px(px(space::S))
            .pt(px(space::S))
            .gap(px(space::S))
            .child(self.canvas(cx))
            .children(self.transport_row(cx));
        div()
            .id("desk")
            .size_full()
            .flex()
            .flex_col()
            .child(
                row()
                    .w_full()
                    .flex_1()
                    .min_h_0()
                    .px(px(space::S))
                    .children(self.takes_slot(cx))
                    .child(preview)
                    .child(self.rail(cx))
                    .children(self.inspector_slot(cx)),
            )
            .children(self.timeline_panel(cx))
    }
    /// The toast over the frame: how far the export is, or what just happened.
    /// Every message about an export, from progress to the result, lands here.
    fn toast(&self, cx: &Context<Self>) -> Option<Stateful<Div>> {
        let (text, tone, progress) = match &self.export_watch {
            Some(watch) => (
                watch.summary(),
                Tone::Text,
                Some(watch.progress().fraction()),
            ),
            None if self.message.visible() => (
                self.message.text.clone(),
                match self.message.level {
                    Level::Info => Tone::Text,
                    Level::Warning => Tone::Warning,
                    Level::Error => Tone::Danger,
                },
                None,
            ),
            None => return None,
        };
        Some(
            row()
                .id("toast")
                .role(Role::Status)
                .aria_label(text.clone())
                .max_w(px(size::TOAST))
                .min_w_0()
                .pl(px(space::L))
                // The close button brings its own padding; the progress bar does not.
                .pr(px(if progress.is_some() {
                    space::L
                } else {
                    space::S
                }))
                .py(px(space::S))
                .gap(px(space::M))
                .rounded(px(radius::LARGE))
                .bg(Tone::Overlay.hsla())
                .border_1()
                .border_color(Tone::BorderStrong)
                .shadow_md()
                .child(ui::text(text, tone).min_w_0().flex_1())
                .map(|el| match progress {
                    Some(fraction) => el.child(
                        Progress::new("export-progress")
                            .xsmall()
                            .value(fraction * 100.)
                            .accessibility_label("Export progress")
                            .w(px(size::PROGRESS))
                            .flex_none(),
                    ),
                    None => el.child(
                        IconButton::new("toast-close", IconName::X, "Dismiss")
                            .small()
                            .on_click(cx.listener(|s, _, _, cx| {
                                s.message = Notice::default();
                                cx.notify();
                            })),
                    ),
                }),
        )
    }

    /// The toast centred over the bottom of its container, `lift` above the bottom.
    fn toast_layer(&self, lift: f32, cx: &Context<Self>) -> Option<Div> {
        self.toast(cx).map(|toast| {
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom(px(lift))
                .px(px(space::L))
                .flex()
                .justify_center()
                .child(toast)
        })
    }
    /// Wake the window when the toast is due to fade, so it leaves without input.
    fn arm_toast(&mut self, cx: &mut Context<Self>) {
        if self.toast_timer.is_some() || !self.message.visible() {
            return;
        }
        if let Some(left) = self.message.left() {
            let timer = cx.background_executor().clone();
            self.toast_timer = Some(cx.spawn(async move |this, cx| {
                timer.timer(left).await;
                this.update(cx, |s, cx| {
                    s.toast_timer = None;
                    cx.notify();
                })
                .ok();
            }));
        }
    }
}
impl Render for Studio {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.opened != self.take {
            self.open_take(w, cx);
        }
        self.arm_toast(cx);
        // Without FFmpeg every thumbnail would fail; they are read once it is back.
        if self.blocking_problem().is_none() {
            self.load_thumbs(w.scale_factor(), cx);
        }
        let desk = if self.recording().is_some() {
            self.desk
                .clone()
                .cached(StyleRefinement::default().size_full())
                .into_any_element()
        } else {
            self.workspace(cx).into_any_element()
        };
        col()
            .id("studio")
            .relative()
            .role(Role::Application)
            .aria_label("Floe")
            .track_focus(&self.focus)
            .size_full()
            .overflow_hidden()
            .bg(Tone::Canvas)
            .text_color(Tone::Text)
            .font_family(self.font)
            // Local transport keys; held keys must never start/stop multiple takes.
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| {
                let k = &e.keystroke;
                let m = &k.modifiers;
                if k.key == "tab" && !m.control && !m.alt && !m.platform && !m.function {
                    if m.shift {
                        w.focus_prev(cx)
                    } else {
                        w.focus_next(cx)
                    }
                    cx.stop_propagation();
                    return;
                }
                // Arrows move the playhead, held too, so holding one scrubs. A focused
                // slider takes them first and stops them here.
                let plain = !m.control && !m.alt && !m.platform && !m.function;
                if plain && matches!(k.key.as_str(), "left" | "right") && !w.has_active_dialog(cx) {
                    s.nudge(k.key == "right", m.shift, w, cx);
                    cx.stop_propagation();
                    return;
                }
                if e.is_held || w.has_active_dialog(cx) {
                    return;
                }
                if k.key == "," && m.secondary(cx) && !m.alt && !m.shift {
                    s.open_settings(w, cx);
                    cx.stop_propagation();
                    return;
                }
                // Undo and redo: Ctrl+Z and Shift+Ctrl+Z (Cmd on macOS), and Ctrl+Y
                // where that is the platform's redo.
                if k.key == "z" && m.secondary(cx) && !m.alt {
                    s.step_history(!m.shift, w, cx);
                    cx.stop_propagation();
                    return;
                }
                if k.key == "y"
                    && m.control
                    && !cfg!(target_os = "macos")
                    && !m.alt
                    && !m.shift
                    && !m.platform
                {
                    s.step_history(false, w, cx);
                    cx.stop_propagation();
                    return;
                }
                if let Some(panel) = layout::panel_for_key(&k.key, m.secondary(cx), m.alt, m.shift)
                {
                    s.fold(panel, cx);
                    cx.stop_propagation();
                    return;
                }
                if m.modified() {
                    return;
                }
                match k.key.as_str() {
                    "r" if s.can_record() => s.toggle(w, cx),
                    "e" => s.open_export(w, cx),
                    "space" => s.toggle_play(cx),
                    "home" => s.seek_to(0., cx),
                    "end" => s.seek_to_end(cx),
                    "i" => s.trim_at_playhead(timeline::TrimEdge::Start, cx),
                    "o" => s.trim_at_playhead(timeline::TrimEdge::End, cx),
                    "c" => s.toggle_cut_mode(cx),
                    "z" => {
                        if let Some(playhead) = s.playhead {
                            s.add_zoom_at(playhead.time(), w, cx);
                        }
                    }
                    "backspace" | "delete" if s.selected_zoom.is_some() => {
                        s.delete_selected_zoom(w, cx)
                    }
                    "escape" if s.exporting() => s.cancel_export(cx),
                    "escape" if s.cut_pending_start.is_some() => {
                        s.cut_pending_start = None;
                        cx.notify();
                    }
                    "escape" if s.cut_mode => s.exit_cut_mode(cx),
                    "escape" if s.selected_zoom.is_some() => s.select_zoom(None, false, w, cx),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(self.top_bar(cx))
            .child(div().flex_1().min_h_0().w_full().child(desk))
            // With a take's frame on screen the toast sits inside it; otherwise it
            // floats at the bottom of the window.
            .when(!self.shows_frame(), |el| {
                el.children(self.toast_layer(space::L, cx))
            })
    }
}
