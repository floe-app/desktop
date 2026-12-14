//! The export dialog: what the next export of the selected take makes. Like Settings,
//! every change is saved at once, so the next export starts from the same choices;
//! the export uses what the dialog shows even if saving fails. When the take already
//! has an export like this one, the dialog shows that file instead of making it again.
use super::*;
use crate::components::{segment, segmented};
use floe_capture::{ExportFormat, ExportOptions, Quality, Resolution, export_frame_rates};

/// An export of the take like the one on screen, made before.
#[derive(Clone, Debug, PartialEq)]
enum Existing {
    /// Being looked for in the background; Export waits for the answer.
    Checking,
    None,
    Found(PathBuf),
}

pub(super) struct ExportPanel {
    studio: WeakEntity<Studio>,
    /// The settings as last saved, which the next change is saved into.
    settings: Settings,
    /// The options on screen; the export uses these.
    options: ExportOptions,
    existing: Existing,
    /// Numbers the looks for an existing export, so only the newest one applies.
    checks: u64,
    /// The studio could export when last seen.
    was_ready: bool,
    error: Option<String>,
}

impl ExportPanel {
    /// The dialog for the selected take of `studio`. The studio is being updated
    /// while it opens the dialog, so it passes what the panel would read from it:
    /// whether it can export now, and the selected take with its look.
    pub(super) fn new(
        studio: &Entity<Studio>,
        settings: Settings,
        ready: bool,
        selected: Option<(PathBuf, Scene)>,
        cx: &mut Context<Self>,
    ) -> Self {
        // The take's size and frame rate are read in the background, and the take may
        // still be opening: show them, and look for an existing export, once they land.
        cx.observe(studio, |this, _, cx| {
            let ready = this.ready(cx);
            if ready && !this.was_ready {
                this.check(cx);
            }
            this.was_ready = ready;
            cx.notify()
        })
        .detach();
        let mut panel = Self {
            studio: studio.downgrade(),
            options: settings.export,
            settings,
            existing: Existing::Checking,
            checks: 0,
            was_ready: false,
            error: None,
        };
        panel.was_ready = ready;
        if ready {
            panel.look_for(selected, cx);
        }
        panel
    }

    /// Look again, for the selected take with its look as it is now.
    fn check(&mut self, cx: &mut Context<Self>) {
        let selected = self.studio.upgrade().and_then(|studio| {
            let studio = studio.read(cx);
            studio.take.clone().map(|take| (take, studio.scene()))
        });
        self.look_for(selected, cx);
    }

    /// Look in the background for an export of `selected`, a take and its look, that
    /// the options on screen would make again.
    fn look_for(&mut self, selected: Option<(PathBuf, Scene)>, cx: &mut Context<Self>) {
        let Some((take, scene)) = selected else {
            self.existing = Existing::None;
            return;
        };
        self.checks += 1;
        let check = self.checks;
        self.existing = Existing::Checking;
        let options = self.options;
        let job = cx
            .background_executor()
            .spawn(async move { floe_capture::existing_export(&take, &scene, &options) });
        cx.spawn(async move |this, cx| {
            // A take that cannot be read has no export to show; the export reports why.
            let found = job.await.ok().flatten();
            let _ = this.update(cx, |this, cx| {
                if this.checks == check {
                    this.existing = found.map_or(Existing::None, Existing::Found);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut ExportOptions)) {
        let mut options = self.options;
        edit(&mut options);
        if options == self.options {
            return;
        }
        self.options = options;
        self.check(cx);
        let next = Settings {
            export: options,
            ..self.settings.clone()
        };
        match next.save() {
            Ok(()) => {
                self.error = None;
                self.settings = next.clone();
                let _ = self
                    .studio
                    .update(cx, |studio, cx| studio.apply_settings(next, cx));
            }
            Err(e) => self.error = Some(format!("Not kept for the next export: {e}")),
        }
        cx.notify();
    }

    /// The studio can start this export now.
    pub(super) fn ready(&self, cx: &App) -> bool {
        self.studio
            .upgrade()
            .is_some_and(|studio| studio.read(cx).export_ready())
    }

    /// Still looking for an export like this one.
    pub(super) fn checking(&self) -> bool {
        self.existing == Existing::Checking
    }

    /// The take already has an export like this one.
    pub(super) fn found(&self) -> bool {
        matches!(self.existing, Existing::Found(_))
    }

    /// What Enter and the dialog's main button do: show the export made before, or
    /// start a new one with the options on screen. False when neither can happen
    /// now, so the dialog stays open.
    pub(super) fn confirm(&self, cx: &mut App) -> bool {
        match &self.existing {
            Existing::Checking => false,
            Existing::Found(file) => {
                let file = file.clone();
                self.studio
                    .update(cx, |studio, cx| studio.show_export(file, cx))
                    .is_ok()
            }
            Existing::None => {
                let options = self.options;
                self.studio
                    .update(cx, |studio, cx| studio.render_take(options, cx))
                    .unwrap_or(false)
            }
        }
    }
}

/// One choice of the export: its name over a note on what the choice makes, and the
/// choices beside them. Every note has room for two lines, so a longer one does not
/// move the rows under it.
fn choice_row(name: &'static str, note: impl Into<SharedString>, choices: Stateful<Div>) -> Div {
    let note_lines = 2. * (font::SMALL * font::LEADING).round();
    row()
        .w_full()
        .gap(px(space::L))
        .justify_between()
        .child(
            col()
                .min_w_0()
                .flex_1()
                .gap(px(space::XXS))
                .child(strong(name))
                .child(small(note.into(), Tone::TextMuted).min_h(px(note_lines))),
        )
        .child(div().w(px(size::EXPORT_CHOICES)).flex_none().child(choices))
}

fn format_note(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Mp4 => "H.264 video. Plays almost anywhere.",
        ExportFormat::Gif => "Looping animation with adaptive palette.",
    }
}

/// The size the export will have: in pixels once the take's size is known, and
/// whether that is the size it was recorded at, since exports are never upscaled.
fn size_note(options: &ExportOptions, source: Option<(u32, u32)>) -> String {
    match source {
        Some(source) => {
            let plan = options.plan(source, 1);
            let pixels = format!("{} \u{00d7} {} px", plan.width, plan.height);
            if (plan.width, plan.height) == source {
                format!("{pixels}, as recorded")
            } else {
                pixels
            }
        }
        None => match options.size.bounds() {
            Some((w, h)) => format!("Up to {w} \u{00d7} {h} px"),
            None => "As recorded".to_owned(),
        },
    }
}

/// `take` is the take's frame rate when known.
fn rate_note(options: &ExportOptions, take: Option<u32>) -> &'static str {
    match take {
        Some(take) if options.frame_rate(take) < take => "Fewer frames and a smaller file.",
        _ => "As recorded.",
    }
}

fn quality_note(quality: Quality) -> &'static str {
    match quality {
        Quality::Standard => "Smallest file. Fine text may look soft.",
        Quality::High => "Sharp text at a moderate file size.",
        Quality::Maximum => "Most detail, largest file, slower export.",
    }
}

impl Render for ExportPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (source, take_fps) = self
            .studio
            .upgrade()
            .and_then(|studio| {
                let studio = studio.read(cx);
                studio
                    .selected()
                    .map(|take| (take.size, take.info.map(|info| info.fps)))
            })
            .unwrap_or_default();
        let o = self.options;
        let format = segmented("export-format", "Format").children(ExportFormat::ALL.map(|f| {
            segment(("export-format", f as usize), f.label(), o.format == f)
                .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |o| o.format = f)))
        }));
        let size = segmented("export-size", "Size").children(Resolution::ALL.map(|r| {
            segment(("export-size", r as usize), r.label(), o.size == r)
                .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |o| o.size = r)))
        }));
        let rates = segmented("export-rate", "Frame rate").map(|el| match take_fps {
            Some(take) => el.children(export_frame_rates(take).into_iter().map(|f| {
                segment(
                    ("export-rate", f as usize),
                    format!("{f} fps"),
                    o.frame_rate(take) == f,
                )
                // The take's own rate is kept as no choice, so a take recorded
                // faster still exports at its own rate.
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.change(cx, |o| o.fps = (f < take).then_some(f))
                }))
            })),
            None => el.child(segment("export-rate-take", "As recorded", true)),
        });
        let quality = segmented("export-quality", "Quality").children(Quality::ALL.map(|q| {
            segment(("export-quality", q as usize), q.label(), o.quality == q)
                .on_click(cx.listener(move |this, _, _, cx| this.change(cx, |o| o.quality = q)))
        }));
        col()
            .w_full()
            .gap(px(space::L))
            .text_color(Tone::Text)
            .child(choice_row("Format", format_note(o.format), format))
            .child(choice_row("Size", size_note(&o, source), size))
            .child(choice_row("Frame rate", rate_note(&o, take_fps), rates))
            .child(choice_row("Quality", quality_note(o.quality), quality))
            .when_some(self.error.clone(), |el, e| el.child(small(e, Tone::Danger)))
    }
}

#[cfg(test)]
mod tests {
    // Named imports: the parent's glob brings GPUI's own `test` attribute.
    use super::{quality_note, rate_note, size_note};
    use floe_capture::{ExportOptions, Quality, Resolution};

    #[test]
    fn the_size_note_gives_pixels_once_the_take_size_is_known() {
        let options = |size| ExportOptions {
            size,
            ..ExportOptions::default()
        };
        let p1080 = options(Resolution::P1080);
        assert_eq!(size_note(&p1080, None), "Up to 1920 \u{00d7} 1080 px");
        assert_eq!(
            size_note(&p1080, Some((2560, 1440))),
            "1920 \u{00d7} 1080 px"
        );
        // Never upscaled: a larger box keeps the take's own size.
        assert_eq!(
            size_note(&options(Resolution::P1440), Some((1920, 1080))),
            "1920 \u{00d7} 1080 px, as recorded"
        );
        assert_eq!(size_note(&options(Resolution::Native), None), "As recorded");
    }

    #[test]
    fn only_a_rate_below_the_take_says_it_drops_frames() {
        let at = |fps| ExportOptions {
            fps,
            ..ExportOptions::default()
        };
        assert_eq!(rate_note(&at(None), Some(60)), "As recorded.");
        assert_eq!(rate_note(&at(Some(60)), Some(30)), "As recorded.");
        assert_eq!(rate_note(&at(Some(24)), None), "As recorded.");
        assert_eq!(
            rate_note(&at(Some(30)), Some(60)),
            "Fewer frames and a smaller file."
        );
    }

    #[test]
    fn every_quality_says_what_it_trades() {
        let notes: Vec<_> = Quality::ALL.into_iter().map(quality_note).collect();
        assert!(notes.iter().all(|n| n.ends_with('.')));
        assert_eq!(
            notes.len(),
            notes
                .iter()
                .collect::<std::collections::BTreeSet<_>>()
                .len()
        );
    }
}
