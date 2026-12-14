//! The look of the selected take, beside the frame. Every change is saved into the
//! take and the still is read again with it.
use super::components::{Rail, RailTab, Slider, Swatch, Switch, section};
use super::look::{BACKDROPS, Backdrop, Dial};
use super::*;
use floe_core::Smoothing;
use gpui::component::slider::SliderEvent;

/// The inspector's pages, one tab each in the rail. Each holds a few controls, so it
/// fits a short window without a control cut off at the panel's edge, and each has
/// room to grow. A new page is a variant here, in `ALL`, with its icon and its
/// controls in `Studio::page_controls`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) enum Page {
    /// Background and frame.
    #[default]
    Look,
    Cursor,
    Zoom,
}

impl Page {
    /// The pages in the rail's order, top to bottom.
    const ALL: [Page; 3] = [Page::Look, Page::Cursor, Page::Zoom];

    fn name(self) -> &'static str {
        match self {
            Page::Look => "Look",
            Page::Cursor => "Cursor",
            Page::Zoom => "Zoom",
        }
    }

    fn icon(self) -> IconName {
        match self {
            Page::Look => IconName::Palette,
            Page::Cursor => IconName::MousePointer2,
            Page::Zoom => IconName::ZoomIn,
        }
    }

    /// Why the page has nothing to style on this system, if so. Only Windows
    /// records the pointer, and the cursor and the zooms both follow it.
    fn unavailable(self) -> Option<&'static str> {
        let pointer = cfg!(windows);
        match self {
            Page::Look => None,
            Page::Cursor | Page::Zoom => {
                (!pointer).then_some("the pointer is recorded only on Windows")
            }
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
    pub(super) fn history_buttons(&self, cx: &Context<Self>) -> Vec<IconButton> {
        if self.selected().is_none() || self.recording().is_some() {
            return Vec::new();
        }
        let locked = self.style_locked();
        let button = |back: bool| {
            let (id, icon, tip, keys, enabled) = if back {
                (
                    "undo",
                    IconName::Undo2,
                    "Undo",
                    "secondary-z",
                    self.history.can_undo(),
                )
            } else {
                (
                    "redo",
                    IconName::Redo2,
                    "Redo",
                    "secondary-shift-z",
                    self.history.can_redo(),
                )
            };
            IconButton::new(id, icon, tip)
                .keys(keys)
                .disabled(locked || !enabled)
                .on_click(cx.listener(move |s, _, w, cx| s.step_history(back, w, cx)))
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
        Switch::new(id, name, on)
            .labelled()
            .disabled(locked)
            .on_change(cx.listener(move |s, on: &bool, _, cx| s.flip(toggle, *on, cx)))
    }

    /// Open `page` in the inspector, unfolding it if it was folded away. The tab of
    /// the page already on screen folds the inspector, as side bars in editors do.
    fn open_page(&mut self, page: Page, cx: &mut Context<Self>) {
        if page.unavailable().is_some() {
            return;
        }
        if self.inspector_open && self.page == page {
            self.fold(layout::Panel::Inspector, cx);
            return;
        }
        self.page = page;
        if self.inspector_open {
            cx.notify();
        } else {
            self.fold(layout::Panel::Inspector, cx);
        }
    }

    /// The page the inspector shows: the one last opened, unless it has nothing to
    /// style on this system.
    fn shown_page(&self) -> Page {
        if self.page.unavailable().is_some() {
            Page::default()
        } else {
            self.page
        }
    }

    /// The rail on the left of the inspector: a tab for each page of the inspector
    /// and, under them, the tools.
    pub(super) fn rail(&self, cx: &Context<Self>) -> Rail {
        let shown = self.shown_page();
        let tabs = Page::ALL.map(|page| {
            RailTab::new(("inspector-page", page as usize), page.icon(), page.name())
                .selected(self.inspector_open && page == shown)
                .unavailable(page.unavailable())
                .on_click(cx.listener(move |s, _, _, cx| s.open_page(page, cx)))
        });
        Rail::new("inspector-pages", "Inspector pages")
            .tabs(tabs)
            .tools(self.rail_tools(cx))
            .animate(self.recording().is_none())
    }

    /// Icon buttons at the bottom of the rail that act on the whole take rather than
    /// on one page, such as cutting it or zooming into the scene. None yet.
    fn rail_tools(&self, _: &Context<Self>) -> Vec<AnyElement> {
        Vec::new()
    }

    /// The inspector panel's content: the page's name over its controls.
    pub(super) fn inspector(&self, cx: &Context<Self>) -> Div {
        let page = self.shown_page();
        let panel = col().w_full().gap(px(space::XL)).child(strong(page.name()));
        if self.take.is_none() {
            return panel.child(small("Select a take to style it.", Tone::TextMuted));
        }
        panel.child(self.page_controls(page, cx))
    }

    /// The controls of one page: background and framing on Look, the pointer on
    /// Cursor and the zooms on clicks on Zoom.
    fn page_controls(&self, page: Page, cx: &Context<Self>) -> Div {
        let locked = self.style_locked();
        let dial = |d: Dial| {
            Slider::new(self.look.state(d), d.name(), d.label(d.get(&self.scene))).disabled(locked)
        };
        let controls = || col().w_full().gap(px(space::M));
        match page {
            Page::Look => col()
                .w_full()
                .gap(px(space::XL))
                .child(section("Background").child(self.backdrops(locked, cx)))
                .child(
                    section("Frame")
                        .child(dial(Dial::Padding))
                        .child(dial(Dial::Corners))
                        .child(dial(Dial::Shadow)),
                ),
            Page::Cursor => controls()
                .child(dial(Dial::Cursor))
                .child(self.switch_for(Toggle::Smooth, locked, cx))
                .child(self.switch_for(Toggle::Ripple, locked, cx)),
            Page::Zoom => controls()
                .child(self.switch_for(Toggle::Zoom, locked, cx))
                .child(dial(Dial::Zoom)),
        }
    }

    /// The backdrops to choose from, one swatch each, the one in use selected.
    fn backdrops(&self, locked: bool, cx: &Context<Self>) -> Stateful<Div> {
        row()
            .id("backdrops")
            .role(Role::RadioGroup)
            .aria_label("Background")
            .flex_wrap()
            .gap(px(space::XS))
            .children(BACKDROPS.iter().enumerate().map(|(i, &b)| {
                Swatch::new(
                    ("backdrop", i),
                    b.name(),
                    b.fill(),
                    self.scene.background == b.background(),
                )
                .disabled(locked)
                .on_click(cx.listener(move |s, _, w, cx| s.pick_backdrop(b, w, cx)))
            }))
    }
}
