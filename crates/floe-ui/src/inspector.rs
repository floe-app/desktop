//! The look of the selected take, beside the frame. Every change is saved into the
//! take and the still is read again with it.
use super::components::{section, segment, segmented, slider_row, swatch};
use super::look::{BACKDROPS, Backdrop, Dial};
use super::*;
use floe_core::Smoothing;
use gpui::component::{
    slider::{Slider, SliderEvent},
    switch::Switch,
};

/// The inspector's pages. Each holds a few controls, so it fits a short window
/// without a heading cut off at the panel's edge, and each has room to grow.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Page {
    /// Background and frame.
    #[default]
    Look,
    Cursor,
    Zoom,
}

impl Page {
    const ALL: [Page; 3] = [Page::Look, Page::Cursor, Page::Zoom];

    fn name(self) -> &'static str {
        match self {
            Page::Look => "Look",
            Page::Cursor => "Cursor",
            Page::Zoom => "Zoom",
        }
    }
}

#[derive(Clone, Copy)]
enum Toggle {
    Zoom,
    Smooth,
    Ripple,
}

impl Studio {
    /// Recording and export read the look, so it cannot change under them. Reading the
    /// still does not lock it: a change made meanwhile is read once that frame lands.
    fn style_locked(&self) -> bool {
        self.recording().is_some() || self.exporting() || self.opening
    }

    /// Follow the sliders. A drag updates the numbers; letting go saves and redraws.
    pub(super) fn watch_look(&self, w: &Window, cx: &mut Context<Self>) {
        for dial in Dial::ALL {
            cx.subscribe_in(
                self.look.state(dial),
                w,
                move |s: &mut Self, _, e: &SliderEvent, _, cx| s.turn(dial, e, cx),
            )
            .detach();
        }
    }

    /// Show `scene` as the look of the take just opened, with nothing to undo.
    pub(super) fn apply_look(&mut self, scene: Scene, w: &mut Window, cx: &mut Context<Self>) {
        self.history = history::History::new(scene.clone());
        self.scene = scene;
        self.look.sync(&self.scene, w, cx);
    }

    /// Save the scene into the open take as one step that can be undone. A drag that
    /// ends where it started saves nothing.
    pub(super) fn commit_scene(&mut self, cx: &mut Context<Self>) {
        // A take still being read would get the look of the one before it.
        if self.opening || !self.history.commit(&self.scene) {
            return;
        }
        if let Some(dir) = self.take.clone() {
            self.save_scene(dir, self.scene.clone(), cx);
        }
    }

    /// Undo (`back`) or redo one change to the look or the trim: the scene is saved
    /// into the take again, and the sliders, zooms, playhead and still follow it.
    pub(super) fn step_history(&mut self, back: bool, w: &mut Window, cx: &mut Context<Self>) {
        if self.style_locked() || self.take.is_none() || self.trimming.is_some() {
            return;
        }
        let state = if back {
            self.history.undo()
        } else {
            self.history.redo()
        };
        let Some(scene) = state else {
            return;
        };
        self.scene = scene;
        self.look.sync(&self.scene, w, cx);
        if let Some(dir) = self.take.clone() {
            self.save_scene(dir, self.scene.clone(), cx);
        }
        self.refresh_zooms();
        self.clamp_to_kept();
        self.show_still(cx);
        cx.notify();
    }

    /// Undo and Redo in the top bar, while a take is open.
    pub(super) fn history_buttons(&self, cx: &Context<Self>) -> Vec<Stateful<Div>> {
        if self.selected().is_none() || self.recording().is_some() {
            return Vec::new();
        }
        let locked = self.style_locked();
        let button = |back: bool| {
            let (id, tip_id, tip, keys, icon, enabled) = if back {
                (
                    "undo",
                    "undo-tip",
                    "Undo",
                    "secondary-z",
                    IconName::Undo2,
                    self.history.can_undo(),
                )
            } else {
                (
                    "redo",
                    "redo-tip",
                    "Redo",
                    "secondary-shift-z",
                    IconName::Redo2,
                    self.history.can_redo(),
                )
            };
            shortcut(
                tip_id,
                tip,
                Some(keys),
                Button::new(id)
                    .ghost()
                    .icon(icon)
                    .accessibility_label(tip)
                    .disabled(locked || !enabled)
                    .on_click(cx.listener(move |s, _, w, cx| s.step_history(back, w, cx))),
            )
        };
        vec![button(true), button(false)]
    }

    fn turn(&mut self, dial: Dial, e: &SliderEvent, cx: &mut Context<Self>) {
        let (SliderEvent::Change(value) | SliderEvent::Release(value)) = e;
        if self.style_locked() || self.take.is_none() {
            return;
        }
        dial.set(&mut self.scene, value.start());
        if matches!(e, SliderEvent::Release(_)) {
            self.restyled(cx);
        }
        cx.notify();
    }

    fn pick_backdrop(&mut self, b: Backdrop, w: &mut Window, cx: &mut Context<Self>) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        self.scene.background = b.background();
        // Without padding a backdrop is hidden behind the recording.
        if !b.is_bare() && self.scene.padding <= 0. {
            look::frame_up(&mut self.scene);
            self.look.sync(&self.scene, w, cx);
        }
        self.restyled(cx);
        cx.notify();
    }

    fn flip(&mut self, toggle: Toggle, on: bool, cx: &mut Context<Self>) {
        if self.style_locked() || self.take.is_none() {
            return;
        }
        match toggle {
            Toggle::Zoom => self.scene.zoom.enabled = on,
            Toggle::Smooth => {
                self.scene.cursor.smoothing = if on {
                    Smoothing::Smooth
                } else {
                    Smoothing::Off
                }
            }
            Toggle::Ripple => self.scene.cursor.click_ripple = on,
        }
        self.restyled(cx);
        cx.notify();
    }

    /// Save the look into the take and read the still again with it.
    fn restyled(&mut self, cx: &mut Context<Self>) {
        self.commit_scene(cx);
        self.refresh_zooms();
        self.show_still(cx);
    }

    /// One save at a time. Looks changed meanwhile wait, the newest per take only, and
    /// are written in turn.
    pub(super) fn save_scene(&mut self, dir: PathBuf, scene: Scene, cx: &mut Context<Self>) {
        if self.saving {
            self.unsaved.retain(|(d, _)| *d != dir);
            self.unsaved.push((dir, scene));
            return;
        }
        self.saving = true;
        let job = cx
            .background_executor()
            .spawn(async move { floe_capture::save_scene(&dir, &scene) });
        cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |s, cx| {
                s.saving = false;
                if let Err(e) = result {
                    s.message = Notice::error(format!("Could not save the look: {e}"));
                    cx.notify();
                }
                if !s.unsaved.is_empty() {
                    let (dir, scene) = s.unsaved.remove(0);
                    s.save_scene(dir, scene, cx);
                }
            });
        })
        .detach();
    }

    fn switch_for(&self, toggle: Toggle, locked: bool, cx: &Context<Self>) -> Switch {
        let (id, name, on) = match toggle {
            Toggle::Zoom => ("zoom", "Zoom on clicks", self.scene.zoom.enabled),
            Toggle::Smooth => (
                "smooth",
                "Smooth movement",
                self.scene.cursor.smoothing != Smoothing::Off,
            ),
            Toggle::Ripple => ("ripple", "Show clicks", self.scene.cursor.click_ripple),
        };
        Switch::new(id)
            .label(name)
            .accessibility_label(name)
            .checked(on)
            .disabled(locked)
            .on_click(cx.listener(move |s, checked: &bool, _, cx| s.flip(toggle, *checked, cx)))
    }

    /// Show one page of the inspector.
    fn show_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if self.page != page {
            self.page = page;
            cx.notify();
        }
    }

    /// Background and framing everywhere; cursor and zoom only where the pointer is
    /// recorded, each on its own page.
    pub(super) fn inspector(&self, cx: &Context<Self>) -> Div {
        let panel = col().w_full().gap(px(space::XL));
        if self.take.is_none() {
            return panel.child(small("Select a take to style it.", Tone::TextMuted));
        }
        let locked = self.style_locked();
        let dial = |d: Dial| {
            slider_row(
                d.name(),
                d.label(d.get(&self.scene)),
                Slider::new(self.look.state(d))
                    .disabled(locked)
                    .accessibility_label(d.name()),
            )
        };
        let swatches = row()
            .id("backdrops")
            .role(Role::RadioGroup)
            .aria_label("Background")
            .flex_wrap()
            .gap(px(space::XS))
            .children(BACKDROPS.iter().enumerate().map(|(i, &b)| {
                swatch(
                    ("backdrop", i),
                    b.name(),
                    b.fill(),
                    self.scene.background == b.background(),
                )
                .when(!locked, |el| {
                    el.on_click(cx.listener(move |s, _, w, cx| s.pick_backdrop(b, w, cx)))
                })
            }));
        // Only Windows records the pointer, so elsewhere the look is the only page.
        let pointer = cfg!(windows);
        let pages = pointer.then(|| {
            segmented("inspector-pages", "Inspector pages").children(Page::ALL.map(|page| {
                segment(
                    ("inspector-page", page as usize),
                    page.name(),
                    self.page == page,
                )
                .on_click(cx.listener(move |s, _, _, cx| s.show_page(page, cx)))
            }))
        });
        let panel = panel.children(pages);
        // The page names its controls, so the cursor and zoom pages need no heading.
        let page = if pointer { self.page } else { Page::Look };
        let controls = || col().w_full().gap(px(space::M));
        match page {
            Page::Look => panel.child(section("Background").child(swatches)).child(
                section("Frame")
                    .child(dial(Dial::Padding))
                    .child(dial(Dial::Corners))
                    .child(dial(Dial::Shadow)),
            ),
            Page::Cursor => panel.child(
                controls()
                    .child(dial(Dial::Cursor))
                    .child(self.switch_for(Toggle::Smooth, locked, cx))
                    .child(self.switch_for(Toggle::Ripple, locked, cx)),
            ),
            Page::Zoom => panel.child(
                controls()
                    .child(self.switch_for(Toggle::Zoom, locked, cx))
                    .child(dial(Dial::Zoom)),
            ),
        }
    }
}
