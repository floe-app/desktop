//! The one settings screen. Every change is saved at once and applies to the next
//! recording or export; there is no separate apply step.
use super::*;
use floe_capture::{FRAME_RATES, Quality, Resolution};
use gpui::component::{
    Disableable, IndexPath,
    button::{Button, ButtonVariants},
    select::{Select, SelectEvent, SelectState},
    switch::Switch,
};

type Choice = Entity<SelectState<Vec<&'static str>>>;

const FPS_LABELS: [&str; 4] = ["15 fps", "24 fps", "30 fps", "60 fps"];
const RESOLUTION_LABELS: [&str; 4] = ["720p", "1080p", "1440p", "Native size"];
const QUALITY_LABELS: [&str; 3] = ["Standard", "High", "Maximum"];

pub(super) struct SettingsPanel {
    studio: WeakEntity<Studio>,
    settings: Settings,
    monitor: Entity<SelectState<Vec<String>>>,
    resolution: Choice,
    fps: Choice,
    quality: Choice,
    encoder: Choice,
    error: Option<String>,
}

fn position<T: PartialEq>(all: &[T], value: &T) -> Option<IndexPath> {
    all.iter().position(|v| v == value).map(IndexPath::new)
}

impl SettingsPanel {
    pub(super) fn new(
        studio: WeakEntity<Studio>,
        settings: Settings,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let choice = |labels: &[&'static str], selected, w: &mut Window, cx: &mut Context<Self>| {
            let labels = labels.to_vec();
            cx.new(|cx| SelectState::new(labels, selected, w, cx))
        };
        let mut names = vec!["Primary (automatic)".to_owned()];
        names.extend(floe_capture::monitors().into_iter().map(|m| m.name));
        let selected = settings
            .monitor
            .as_ref()
            .map_or(Some(0), |n| names.iter().position(|v| v == n));
        let monitor = cx.new(|cx| SelectState::new(names, selected.map(IndexPath::new), w, cx));
        cx.subscribe_in(
            &monitor,
            w,
            |this, _, e: &SelectEvent<Vec<String>>, _, cx| {
                let SelectEvent::Confirm(Some(name)) = e else {
                    return;
                };
                this.change(cx, |s| {
                    s.monitor = (name != "Primary (automatic)").then(|| name.clone())
                });
            },
        )
        .detach();
        let resolution = choice(
            &RESOLUTION_LABELS,
            position(&Resolution::ALL, &settings.resolution),
            w,
            cx,
        );
        let fps = choice(&FPS_LABELS, position(&FRAME_RATES, &settings.fps), w, cx);
        let quality = choice(
            &QUALITY_LABELS,
            position(&Quality::ALL, &settings.quality),
            w,
            cx,
        );
        let encoder = choice(
            &["Auto", "CPU"],
            Some(IndexPath::new(usize::from(settings.cpu_encoder))),
            w,
            cx,
        );
        cx.subscribe_in(&encoder, w, |this, _, e: &SelectEvent<_>, _, cx| {
            let SelectEvent::Confirm(Some(label)) = e else {
                return;
            };
            this.change(cx, |s| s.cpu_encoder = *label == "CPU");
        })
        .detach();
        let pick = |labels: &'static [&'static str], value: &Option<&'static str>| {
            value.and_then(|v| labels.iter().position(|l| *l == v))
        };
        cx.subscribe_in(&resolution, w, move |this, _, e: &SelectEvent<_>, _, cx| {
            let SelectEvent::Confirm(value) = e;
            if let Some(i) = pick(&RESOLUTION_LABELS, value) {
                this.change(cx, |s| s.resolution = Resolution::ALL[i]);
            }
        })
        .detach();
        cx.subscribe_in(&fps, w, move |this, _, e: &SelectEvent<_>, _, cx| {
            let SelectEvent::Confirm(value) = e;
            if let Some(i) = pick(&FPS_LABELS, value) {
                this.change(cx, |s| s.fps = FRAME_RATES[i]);
            }
        })
        .detach();
        cx.subscribe_in(&quality, w, move |this, _, e: &SelectEvent<_>, _, cx| {
            let SelectEvent::Confirm(value) = e;
            if let Some(i) = pick(&QUALITY_LABELS, value) {
                this.change(cx, |s| s.quality = Quality::ALL[i]);
            }
        })
        .detach();
        Self {
            studio,
            monitor,
            settings,
            resolution,
            fps,
            quality,
            encoder,
            error: None,
        }
    }

    /// Save first; the studio only adopts settings that reached the disk.
    fn change(&mut self, cx: &mut Context<Self>, edit: impl FnOnce(&mut Settings)) {
        let mut next = self.settings.clone();
        edit(&mut next);
        if next == self.settings {
            return;
        }
        match next.save() {
            Ok(()) => {
                self.error = None;
                self.settings = next.clone();
                let _ = self
                    .studio
                    .update(cx, |studio, cx| studio.apply_settings(next, cx));
            }
            Err(e) => self.error = Some(format!("Could not save settings: {e}")),
        }
        cx.notify();
    }

    fn choose_folder(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Use folder".into()),
        });
        cx.spawn_in(w, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(folder) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.change(cx, |s| s.library = Some(folder));
                });
            }
        })
        .detach();
    }

    fn folder_label(&self) -> String {
        match self.settings.library() {
            Ok(p) => p.display().to_string(),
            Err(e) => e.to_string(),
        }
    }
}

fn setting(name: &'static str, note: &'static str, control: impl IntoElement) -> Div {
    row()
        .w_full()
        .gap(px(16.))
        .py(px(10.))
        .justify_between()
        .child(
            col()
                .min_w(px(0.))
                .flex_1()
                .gap(px(2.))
                .child(text(name, 14., Tone::Text, FontWeight::MEDIUM))
                .child(text(note, 12., Tone::TextTertiary, FontWeight::NORMAL)),
        )
        .child(div().w(px(170.)).flex_none().child(control))
}

impl Render for SettingsPanel {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let env_library = std::env::var_os("FLOE_LIBRARY").is_some();
        let folder = col()
            .w_full()
            .gap(px(8.))
            .py(px(10.))
            .child(text("Output folder", 14., Tone::Text, FontWeight::MEDIUM))
            .child(
                mono(self.folder_label(), 12., Tone::TextSecondary)
                    .w_full()
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(radius::CONTROL))
                    .bg(Tone::App)
                    .border_1()
                    .border_color(Tone::BorderSubtle)
                    .truncate(),
            )
            .child(if env_library {
                row().child(text(
                    "Set by the FLOE_LIBRARY environment variable.",
                    12.,
                    Tone::TextTertiary,
                    FontWeight::NORMAL,
                ))
            } else {
                row()
                    .gap(px(8.))
                    .child(
                        Button::new("choose-folder")
                            .outline()
                            .label("Choose folder…")
                            .on_click(cx.listener(|this, _, w, cx| this.choose_folder(w, cx))),
                    )
                    .child(
                        Button::new("default-folder")
                            .ghost()
                            .label("Use Videos/Floe")
                            .disabled(self.settings.library.is_none())
                            .on_click(
                                cx.listener(|this, _, _, cx| this.change(cx, |s| s.library = None)),
                            ),
                    )
            });
        col()
            .w_full()
            .text_color(Tone::Text)
            .child(setting(
                "Resolution",
                "Largest size for recordings and exports. Never upscaled.",
                Select::new(&self.resolution)
                    .id("resolution")
                    .accessibility_label("Resolution"),
            ))
            .child(rule())
            .child(setting(
                "Frame rate",
                "Exports keep the rate a take was recorded at.",
                Select::new(&self.fps)
                    .id("fps")
                    .accessibility_label("Frame rate"),
            ))
            .child(rule())
            .child(setting(
                "Quality",
                "Higher keeps more detail in larger files.",
                Select::new(&self.quality)
                    .id("quality")
                    .accessibility_label("Quality"),
            ))
            .child(rule())
            .when(cfg!(windows), |el| {
                el.child(setting(
                    "Encoder",
                    "Auto tests available hardware; CPU uses x264.",
                    Select::new(&self.encoder)
                        .id("encoder")
                        .accessibility_label("Capture encoder"),
                ))
                .child(rule())
                .child(setting(
                    "Monitor",
                    "Capture this display only.",
                    Select::new(&self.monitor)
                        .id("monitor")
                        .accessibility_label("Capture monitor"),
                ))
                .child(rule())
                .child(setting(
                    "Use GDI capture",
                    "Skip Desktop Duplication for this display.",
                    row().justify_end().child(
                        Switch::new("force-gdi")
                            .checked(self.settings.force_gdi)
                            .accessibility_label("Use GDI capture")
                            .on_click(cx.listener(|this, on: &bool, _, cx| {
                                this.change(cx, |s| s.force_gdi = *on)
                            })),
                    ),
                ))
                .child(rule())
            })
            .child(setting(
                "Microphone",
                "Record the default microphone with the screen.",
                row().justify_end().child(
                    Switch::new("microphone")
                        .checked(self.settings.microphone)
                        .accessibility_label("Record microphone")
                        .on_click(cx.listener(|this, on: &bool, _, cx| {
                            let on = *on;
                            this.change(cx, |s| s.microphone = on)
                        })),
                ),
            ))
            .child(rule())
            .child(folder)
            .child(match &self.error {
                Some(e) => text(e.clone(), 12., Tone::Danger, FontWeight::NORMAL),
                None => text(
                    "Changes are saved at once and apply to the next recording or export.",
                    12.,
                    Tone::TextTertiary,
                    FontWeight::NORMAL,
                ),
            })
    }
}
