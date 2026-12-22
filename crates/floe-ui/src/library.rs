//! The take list: takes grouped by the day they started, each with a thumbnail, its
//! start time and its length. Metadata and thumbnails are read off the UI thread; a
//! row shows what is known so far and never blocks selection. Thumbnails live in
//! memory only, so a take's folder is never written to.
use super::review::from_rgba;
use super::*;
use chrono::{DateTime, Datelike, Local};
use floe_capture::TakeInfo;
use std::time::SystemTime;

pub(super) struct TakeEntry {
    pub path: PathBuf,
    started: Option<SystemTime>,
    pub info: Option<TakeInfo>,
    /// Source size in pixels, probed when the take is first selected.
    pub size: Option<(u32, u32)>,
    /// The source has a microphone track; found with `size`.
    pub audio: bool,
    probed: bool,
    focus: FocusHandle,
    /// A frame of the source at the list's size in physical pixels, once read.
    pub thumb: Option<Arc<RenderImage>>,
    /// The thumbnail was asked for at the current window scale.
    thumb_asked: bool,
}

/// Take directories in the library, newest first.
fn scan(settings: &Settings) -> io::Result<Vec<PathBuf>> {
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

/// `m:ss`, or `h:mm:ss` from one hour, for live ticking clocks (recording elapsed
/// time and export time remaining).
pub(super) fn clock(seconds: u64) -> String {
    let (h, m, s) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

/// Compact human-readable duration (`4s`, `1m 45s`, `0.4s` below one second) so
/// lengths read apart from clock timestamps like `0:06.95`.
pub(super) fn duration(seconds: f64) -> String {
    if !seconds.is_finite() || seconds <= 0.0 {
        return "0s".to_owned();
    }
    if seconds < 0.95 {
        return format!("{:.1}s", seconds.max(0.1));
    }
    let total = seconds.round() as u64;
    if total < 60 {
        return format!("{total}s");
    }
    let (h, m, s) = (total / 3600, total / 60 % 60, total % 60);
    if h > 0 {
        if m == 0 {
            format!("{h}h")
        } else {
            format!("{h}h {m}m")
        }
    } else if s == 0 {
        format!("{m}m")
    } else {
        format!("{m}m {s}s")
    }
}

/// "Today", "Yesterday", a weekday within the last week, then a date.
fn day_label(started: DateTime<Local>, now: DateTime<Local>) -> String {
    match (now.date_naive() - started.date_naive()).num_days() {
        0 => "Today".into(),
        1 => "Yesterday".into(),
        2..=6 => started.format("%A").to_string(),
        _ if started.year() == now.year() => started.format("%-d %b").to_string(),
        _ => started.format("%-d %b %Y").to_string(),
    }
}

/// "Today 14:32", "Yesterday 09:10", a weekday within the last week, then a date.
fn started_label(started: DateTime<Local>, now: DateTime<Local>) -> String {
    format!("{} {}", day_label(started, now), started.format("%H:%M"))
}

impl TakeEntry {
    fn title(&self, now: DateTime<Local>) -> String {
        match self.started {
            Some(t) => started_label(t.into(), now),
            None => name(&self.path),
        }
    }
    /// The day heading the take is listed under; `None` when its start is unknown.
    fn day(&self, now: DateTime<Local>) -> Option<String> {
        self.started.map(|t| day_label(t.into(), now))
    }
    /// The take's name within its day: its start time, or its folder name.
    fn time(&self) -> String {
        match self.started {
            Some(t) => DateTime::<Local>::from(t).format("%H:%M").to_string(),
            None => name(&self.path),
        }
    }
    fn length(&self) -> Option<String> {
        self.info.map(|i| duration(i.duration))
    }
}

impl Studio {
    pub(super) fn refresh_takes(&mut self, cx: &mut Context<Self>) {
        let paths = match scan(&self.settings) {
            Ok(paths) => paths,
            Err(e) => {
                // List nothing rather than the takes of a folder that is no longer chosen,
                // returning every thumbnail's GPU texture first.
                for gone in std::mem::take(&mut self.takes) {
                    if let Some(image) = gone.thumb {
                        cx.drop_image(image, None);
                    }
                }
                self.take = None;
                self.output = None;
                self.unreadable = true;
                let next = if std::env::var_os("FLOE_LIBRARY").is_some() {
                    "Set FLOE_LIBRARY to another folder."
                } else {
                    "Choose another folder in Settings."
                };
                self.message =
                    Notice::error(format!("Could not read the takes folder: {e}. {next}"));
                return;
            }
        };
        // The folder reads again: its error no longer applies.
        if std::mem::replace(&mut self.unreadable, false) {
            self.message = Notice::default();
        }
        let mut old = std::mem::take(&mut self.takes);
        self.takes = paths
            .into_iter()
            .map(|path| match old.iter().position(|t| t.path == path) {
                Some(i) => old.swap_remove(i),
                None => TakeEntry {
                    started: floe_capture::take_started(&path),
                    path,
                    info: None,
                    size: None,
                    audio: false,
                    probed: false,
                    focus: cx.focus_handle(),
                    thumb: None,
                    thumb_asked: false,
                },
            })
            .collect();
        // Takes no longer in the folder give their thumbnails back to the GPU.
        for gone in old {
            if let Some(image) = gone.thumb {
                cx.drop_image(image, None);
            }
        }
        if !self
            .take
            .as_ref()
            .is_some_and(|p| self.takes.iter().any(|t| &t.path == p))
        {
            self.take = self.takes.first().map(|t| t.path.clone());
            self.output = None
        }
        self.load_info(cx);
        self.load_size(cx);
    }

    /// Length and rate of every take not read yet, in one background job.
    fn load_info(&mut self, cx: &mut Context<Self>) {
        let missing: Vec<PathBuf> = self
            .takes
            .iter()
            .filter(|t| t.info.is_none())
            .map(|t| t.path.clone())
            .collect();
        if missing.is_empty() {
            return;
        }
        let job = cx.background_executor().spawn(async move {
            missing
                .into_iter()
                .map(|p| {
                    let info = floe_capture::take_info(&p).ok();
                    (p, info)
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let found = job.await;
            let _ = this.update(cx, |s, cx| {
                for (path, info) in found {
                    if let Some(t) = s.takes.iter_mut().find(|t| t.path == path) {
                        t.info = info
                    }
                }
                cx.notify()
            });
        })
        .detach();
    }

    /// Thumbnails of the takes that have none at the window's `scale`, each read in
    /// its own background job so they appear as they are ready. A change of scale
    /// reads them all again at the new size in physical pixels.
    pub(super) fn load_thumbs(&mut self, scale: f32, cx: &mut Context<Self>) {
        if scale != self.thumb_scale {
            self.thumb_scale = scale;
            for t in &mut self.takes {
                t.thumb_asked = false;
            }
        }
        let max = (
            (size::THUMB_W * scale).round() as u32,
            (size::THUMB_H * scale).round() as u32,
        );
        for t in self.takes.iter_mut().filter(|t| !t.thumb_asked) {
            t.thumb_asked = true;
            let path = t.path.clone();
            let job = cx.background_executor().spawn({
                let path = path.clone();
                async move {
                    floe_capture::thumbnail(&path, max)
                        .and_then(|f| from_rgba(f.rgba, f.width, f.height))
                        .ok()
                }
            });
            cx.spawn(async move |this, cx| {
                let image = job.await;
                let _ = this.update(cx, |s, cx| {
                    let slot = s.takes.iter_mut().find(|t| t.path == path);
                    match (slot, image) {
                        (Some(t), Some(image)) => {
                            if let Some(old) = t.thumb.replace(image) {
                                cx.drop_image(old, None);
                            }
                        }
                        (None, Some(image)) => cx.drop_image(image, None),
                        _ => {}
                    }
                    cx.notify()
                });
            })
            .detach();
        }
    }

    /// Read again what failed while FFmpeg was missing: thumbnails and the selected
    /// take's size.
    pub(super) fn retry_reads(&mut self, cx: &mut Context<Self>) {
        for t in &mut self.takes {
            t.thumb_asked &= t.thumb.is_some();
            t.probed &= t.size.is_some();
        }
        self.load_size(cx);
    }

    /// Source size of the selected take and whether it has sound, probed once.
    fn load_size(&mut self, cx: &mut Context<Self>) {
        let Some(t) = self
            .takes
            .iter_mut()
            .find(|t| Some(&t.path) == self.take.as_ref() && !t.probed)
        else {
            return;
        };
        t.probed = true;
        let path = t.path.clone();
        let job = cx.background_executor().spawn({
            let path = path.clone();
            async move { floe_capture::source_info(&path).ok() }
        });
        cx.spawn(async move |this, cx| {
            let source = job.await;
            let _ = this.update(cx, |s, cx| {
                if let Some(t) = s.takes.iter_mut().find(|t| t.path == path) {
                    t.size = source.map(|s| s.size);
                    t.audio = source.is_some_and(|s| s.audio);
                    cx.notify()
                }
            });
        })
        .detach();
    }

    /// The selected take as the top bar names it: "Today 17:39 · 0:33".
    pub(super) fn heading(&self) -> Option<String> {
        let take = self.selected()?;
        let title = take.title(Local::now());
        Some(match take.length() {
            Some(length) => format!("{title} · {length}"),
            None => title,
        })
    }

    pub(super) fn selected(&self) -> Option<&TakeEntry> {
        let p = self.take.as_ref()?;
        self.takes.iter().find(|t| &t.path == p)
    }

    fn select(&mut self, i: usize, w: &mut Window, cx: &mut Context<Self>) {
        let Some(path) = self.takes.get(i).map(|t| t.path.clone()) else {
            return;
        };
        if self.busy() || self.take.as_ref() == Some(&path) {
            return;
        }
        self.clear_review(w, cx);
        self.take = Some(path);
        self.output = None;
        self.load_size(cx);
        cx.notify()
    }

    /// Open the selected take: its look, the playhead and the still. `render` calls this
    /// whenever the selection has moved, so every way a take becomes selected is
    /// covered, including a new recording and a take that disappeared. The take is
    /// read in the background; until it arrives its look is locked.
    pub(super) fn open_take(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        self.opened = self.take.clone();
        self.reader.forget();
        self.clear_review(w, cx);
        self.pointer = None;
        self.zooms.clear();
        self.selected_zoom = None;
        self.clear_timeline_interactions();
        self.reset_timeline_zoom(w, cx);
        // Any read still under way is now stale, including one for this same take
        // when the selection went A, B, A: it must not land after this one.
        let read = self.reads.start();
        let Some(dir) = self.take.clone() else {
            self.opening = false;
            self.take_read(None, w, cx);
            return;
        };
        // Capture this before reading. The write may finish after the worker
        // reads the old file but before its result reaches the window.
        let pending = self.saves.latest(&dir).cloned();
        self.opening = true;
        let job = cx
            .background_executor()
            .spawn(async move { floe_capture::open_take(&dir) });
        cx.spawn_in(w, async move |this, cx| {
            let opened = job.await;
            let _ = this.update_in(cx, |s, w, cx| {
                // Only the newest read applies its look, playhead and still. A
                // selection that moved since then has started its own read, or
                // will on the next render, when `take` is already past `opened`.
                if !s.reads.is(read) || s.opened != s.take {
                    return;
                }
                s.opening = false;
                let opened = match opened {
                    Ok(mut opened) => {
                        if let Some(scene) = pending {
                            opened.head.scene = scene;
                        }
                        Some(opened)
                    }
                    Err(e) => {
                        s.message = Notice::warning(format!("Take unavailable: {e}"));
                        None
                    }
                };
                s.take_read(opened, w, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Show the take just read, or an empty studio when there is none.
    fn take_read(
        &mut self,
        opened: Option<floe_capture::OpenedTake>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let info = opened.as_ref().map(|o| o.head.info);
        let scene = match opened {
            Some(o) => {
                self.pointer = Some((o.pointer, o.head.info.duration));
                o.head.scene
            }
            None => Scene::default(),
        };
        self.apply_look(scene, w, cx);
        self.place_playhead(info, w, cx);
        self.refresh_zooms();
        self.reconcile_selected_zoom(w, cx);
        self.show_still(cx);
    }

    /// Up, Down, Home and End move the selection and keyboard focus together.
    fn step(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let n = self.takes.len();
        if self.busy() || n == 0 || e.keystroke.modifiers.modified() {
            return;
        }
        let at = self
            .take
            .as_ref()
            .and_then(|p| self.takes.iter().position(|t| &t.path == p))
            .unwrap_or(0);
        let next = match e.keystroke.key.as_str() {
            "up" => at.saturating_sub(1),
            "down" => (at + 1).min(n - 1),
            "home" => 0,
            "end" => n - 1,
            _ => return,
        };
        self.select(next, w, cx);
        self.takes[next].focus.focus(w, cx);
        cx.stop_propagation();
    }

    /// A take's thumbnail, drawn one image pixel per screen pixel, or an empty frame
    /// of the same size while it is read.
    fn thumb(&self, t: &TakeEntry) -> Div {
        let frame = div()
            .w(px(size::THUMB_W))
            .h(px(size::THUMB_H))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(radius::THUMB))
            .overflow_hidden()
            .bg(Tone::Canvas);
        match &t.thumb {
            Some(image) => {
                let pixels = image.size(0);
                let scale = self.thumb_scale.max(0.5);
                frame.child(
                    img(image.clone())
                        .flex_none()
                        .w(px(pixels.width.0 as f32 / scale))
                        .h(px(pixels.height.0 as f32 / scale)),
                )
            }
            None => frame,
        }
    }

    /// The list is one tab stop (the selected take); arrow keys move within it. Takes
    /// are grouped under the day they started, newest first.
    pub(super) fn take_list(&self, cx: &Context<Self>) -> Stateful<Div> {
        let busy = self.busy();
        let recording = self.recording().is_some();
        let n = self.takes.len();
        let now = Local::now();
        let mut group = col()
            .id("takes")
            .role(Role::RadioGroup)
            .aria_label("Takes")
            .gap(px(space::XXS))
            .on_key_down(cx.listener(|s, e: &KeyDownEvent, w, cx| s.step(e, w, cx)));
        let mut day: Option<Option<String>> = None;
        // A recording holds the top of the list, under today, where its take lands
        // when saved. It is the selection meanwhile: the window shows the recording,
        // not the take open before it.
        if recording {
            let today = day_label(now, now);
            group = group
                .child(
                    small(today.clone(), Tone::TextMuted)
                        .px(px(space::S))
                        .pb(px(space::XS)),
                )
                .child(new_take_row());
            day = Some(Some(today));
        } else if n == 0 && !self.unreadable && (self.tools_checked || !self.can_record()) {
            // The invitation to record waits for FFmpeg's check, so it is never
            // taken back.
            group = group.child(
                text(
                    if self.can_record() {
                        "No takes yet. Press R to record."
                    } else {
                        "No takes in this folder."
                    },
                    Tone::TextMuted,
                )
                .px(px(space::S)),
            );
        }
        for (i, t) in self.takes.iter().enumerate() {
            let this_day = t.day(now);
            if day.as_ref() != Some(&this_day) {
                let first = day.is_none();
                group = group.child(
                    small(
                        this_day.clone().unwrap_or_else(|| "Other".into()),
                        Tone::TextMuted,
                    )
                    .px(px(space::S))
                    .pb(px(space::XS))
                    .when(!first, |el| el.pt(px(space::M))),
                );
                day = Some(this_day);
            }
            let selected = !recording && self.take.as_ref() == Some(&t.path);
            let title = t.title(now);
            let length = t.length();
            let spoken = match &length {
                Some(l) => format!("{title}, {l}"),
                None => title,
            };
            let line = list_row(("take", i), selected)
                .role(Role::RadioButton)
                .aria_label(spoken)
                .aria_toggled(selected.into())
                .aria_position_in_set(i + 1)
                .aria_size_of_set(n)
                .child(self.thumb(t))
                .child(
                    col()
                        .min_w_0()
                        .flex_1()
                        .gap(px(space::XXS))
                        .child(text(t.time(), Tone::Text).truncate())
                        .children(length.map(|l| mono(l, font::SMALL, Tone::TextMuted))),
                );
            if busy {
                group = group.child(line);
                continue;
            }
            let line = line
                .track_focus(&t.focus.clone().tab_stop(selected))
                .when(!selected, |el| el.hover(|s| s.bg(Tone::Hover)))
                .focus_visible(|s| s.border_color(Tone::Accent))
                .on_click(cx.listener(move |s, _, w, cx| s.select(i, w, cx)));
            group = group.child(focus::reveal(&self.scroll, &t.focus, line));
        }
        group
    }
}

/// The row a recording holds at the top of the list until its take is saved: the
/// recording mark where the thumbnail will be, with the selection's fill. It takes
/// no input; Stop and R end the recording, and the top bar's timer announces it.
fn new_take_row() -> Stateful<Div> {
    list_row("new-take", true)
        .child(
            div()
                .w(px(size::THUMB_W))
                .h(px(size::THUMB_H))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius::THUMB))
                .bg(Tone::Canvas)
                .child(record_mark()),
        )
        .child(text("New take", Tone::Text).min_w_0().truncate())
}

#[cfg(test)]
mod tests {
    use super::{clock, day_label, duration, started_label};
    use chrono::{Local, TimeZone};

    #[test]
    fn lengths_read_like_a_clock() {
        assert_eq!(clock(0), "0:00");
        assert_eq!(clock(42), "0:42");
        assert_eq!(clock(605), "10:05");
        assert_eq!(clock(3725), "1:02:05");
    }

    #[test]
    fn durations_read_in_plain_units() {
        assert_eq!(duration(0.0), "0s");
        assert_eq!(duration(0.42), "0.4s");
        assert_eq!(duration(4.0), "4s");
        assert_eq!(duration(13.2), "13s");
        assert_eq!(duration(60.0), "1m");
        assert_eq!(duration(105.0), "1m 45s");
        assert_eq!(duration(3600.0), "1h");
        assert_eq!(duration(3725.0), "1h 2m");
    }

    #[test]
    fn start_times_name_the_day_people_think_of() {
        let at = |y, mo, d, h, mi| Local.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap();
        let now = at(2026, 11, 30, 15, 0);
        assert_eq!(started_label(at(2026, 11, 30, 14, 32), now), "Today 14:32");
        assert_eq!(
            started_label(at(2026, 11, 29, 9, 10), now),
            "Yesterday 09:10"
        );
        assert_eq!(
            started_label(at(2026, 11, 26, 18, 2), now),
            "Thursday 18:02"
        );
        assert_eq!(started_label(at(2026, 10, 21, 18, 2), now), "21 Oct 18:02");
        assert_eq!(
            started_label(at(2025, 12, 31, 8, 0), now),
            "31 Dec 2025 08:00"
        );
    }

    #[test]
    fn takes_group_under_the_day_they_started() {
        let at = |y, mo, d, h, mi| Local.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap();
        let now = at(2026, 11, 30, 15, 0);
        assert_eq!(day_label(at(2026, 11, 30, 0, 5), now), "Today");
        assert_eq!(day_label(at(2026, 11, 29, 23, 55), now), "Yesterday");
        assert_eq!(day_label(at(2026, 11, 24, 12, 0), now), "Tuesday");
        assert_eq!(day_label(at(2026, 11, 23, 12, 0), now), "23 Nov");
        assert_eq!(day_label(at(2025, 11, 30, 12, 0), now), "30 Nov 2025");
    }
}
