//! The look of the selected take, beside the frame. Every change is saved into the
//! take and the still is read again with it.
use super::components::{Rail, RailTab, Slider, Swatch, Switch, divider, section};
use super::look::{BACKDROPS, Backdrop, Dial};
use super::*;
use floe_core::Smoothing;
use gpui::{Animation, AnimationExt as _, component::slider::SliderEvent, ease_out_quint};
use std::time::Instant;

/// Duration of a full inspector fold or unfold transition.
const PANEL_TRANSITION: Duration = Duration::from_millis(180);
/// Duration of the directional crossfade when switching inspector pages.
const PAGE_TRANSITION: Duration = Duration::from_millis(160);

/// An in-flight fold or unfold of the inspector panel, from `from` (0 = folded,
/// 1 = open) to `to`. Reversing mid-flight starts from the live visual position
/// and scales the duration to the remaining travel, so rapid toggles stay crisp.
#[derive(Clone, Copy, Debug)]
pub(super) struct PanelMotion {
    from: f32,
    to: f32,
    duration: Duration,
    started: Instant,
    pub generation: u64,
}

impl PanelMotion {
    pub(super) fn start(from: f32, to: f32, generation: u64, now: Instant) -> Self {
        let distance = (to - from).abs().clamp(0.25, 1.);
        let millis = (PANEL_TRANSITION.as_millis() as f32 * distance).round() as u64;
        let duration = Duration::from_millis(millis);
        Self {
            from,
            to,
            duration,
            started: now,
            generation,
        }
    }

    pub(super) fn duration(self) -> Duration {
        self.duration
    }

    /// Visual progress (0..=1) at eased normalized `t`.
    pub(super) fn at(self, t: f32) -> f32 {
        (self.from + (self.to - self.from) * t).clamp(0., 1.)
    }

    /// Live visual progress at `now`, matching GPUI's quintic ease-out curve.
    pub(super) fn progress(self, now: Instant) -> f32 {
        let secs = self.duration.as_secs_f32();
        if secs <= 0. {
            return self.to;
        }
        let raw = (now.saturating_duration_since(self.started).as_secs_f32() / secs).clamp(0., 1.);
        let eased = 1. - (1. - raw).powi(5);
        self.at(eased)
    }
}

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

    /// Whether every control on this page still holds its new-take default.
    fn is_default(self, scene: &Scene) -> bool {
        let base = Scene::default();
        match self {
            Page::Look => {
                scene.background == base.background
                    && scene.padding == base.padding
                    && scene.corner_radius == base.corner_radius
                    && scene.shadow == base.shadow
            }
            Page::Cursor => scene.cursor == base.cursor,
            Page::Zoom => scene.zoom == base.zoom,
        }
    }

    /// Restores only this page's fields to their new-take defaults.
    fn reset(self, scene: &mut Scene) {
        let base = Scene::default();
        match self {
            Page::Look => {
                scene.background = base.background;
                scene.padding = base.padding;
                scene.corner_radius = base.corner_radius;
                scene.shadow = base.shadow;
            }
            Page::Cursor => scene.cursor = base.cursor,
            Page::Zoom => scene.zoom = base.zoom,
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

    /// Restore `page`'s controls to their new-take defaults as one undoable step.
    fn reset_page(&mut self, page: Page, w: &mut Window, cx: &mut Context<Self>) {
        if self.style_locked() || self.take.is_none() || page.is_default(&self.scene) {
            return;
        }
        page.reset(&mut self.scene);
        self.look.sync(&self.scene, w, cx);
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
        let previous = self.page;
        self.page = page;
        if self.inspector_open {
            if self.recording().is_none() && previous != page {
                self.page_direction = if (page as usize) > (previous as usize) {
                    1.
                } else {
                    -1.
                };
                self.page_transition += 1;
            }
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
            let selected = self.inspector_open && page == shown;
            RailTab::new(("inspector-page", page as usize), page.icon(), page.name())
                .selected(selected)
                .when(selected, |t| t.keys("secondary-alt-b"))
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

    /// The inspector panel: a pinned header over a scrollable controls body, wrapped
    /// in an animated slot while folding or unfolding.
    pub(super) fn inspector_slot(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let motion = self.inspector_motion.filter(|_| self.recording().is_none());
        if !self.inspector_open && motion.is_none() {
            return None;
        }
        let card = self
            .inspector_card(cx)
            .ml(px(space::S))
            .w(px(size::INSPECTOR))
            .h_full()
            .flex_none();
        match motion {
            Some(motion) => {
                let slot_w = size::INSPECTOR + space::S;
                Some(
                    div()
                        .h_full()
                        .flex_none()
                        .overflow_hidden()
                        .child(card)
                        .with_animation(
                            ("inspector-fold", motion.generation),
                            Animation::new(motion.duration()).with_easing(ease_out_quint()),
                            move |el, t| {
                                let p = motion.at(t);
                                el.w(px(slot_w * p)).opacity(p)
                            },
                        )
                        .into_any_element(),
                )
            }
            None => Some(card.into_any_element()),
        }
    }

    /// The inspector card itself: pinned page title separated by a hairline from its
    /// scrollable controls. When a take has non-default values on this page, a quiet
    /// reset button sits at the end of the header.
    fn inspector_card(&self, cx: &Context<Self>) -> Div {
        let page = self.shown_page();
        let reset = (self.take.is_some() && !page.is_default(&self.scene)).then(|| {
            IconButton::new(
                ("reset-page", page as usize),
                IconName::RotateCcw,
                format!("Reset {}", page.name()),
            )
            .small()
            .disabled(self.style_locked())
            .on_click(cx.listener(move |s, _, w, cx| s.reset_page(page, w, cx)))
        });
        let header = panel_header(page.name()).children(reset);
        let content = if self.take.is_none() {
            div().child(small("Select a take to style it.", Tone::TextMuted))
        } else {
            self.page_controls(page, cx)
        };
        let body_inner = if self.page_transition > 0 && self.recording().is_none() {
            let dir = self.page_direction;
            content
                .relative()
                .with_animation(
                    ("inspector-page-in", self.page_transition),
                    Animation::new(PAGE_TRANSITION).with_easing(ease_out_quint()),
                    move |el, t| el.top(px((1. - t) * dir * space::S)).opacity(t),
                )
                .into_any_element()
        } else {
            content.into_any_element()
        };
        let body = div()
            .id("look-scroll")
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_y_scroll()
            .p(px(space::L))
            .child(body_inner);
        panel().overflow_hidden().child(header).child(body)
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
                .gap(px(space::M))
                .child(section("Background").child(self.backdrops(locked, cx)))
                .child(divider())
                .child(
                    section("Frame").child(
                        controls()
                            .child(dial(Dial::Padding))
                            .child(dial(Dial::Corners))
                            .child(dial(Dial::Shadow)),
                    ),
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
            .gap(px(space::S))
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

#[cfg(test)]
mod tests {
    use super::{PANEL_TRANSITION, PanelMotion};
    use crate::design::{font, size, space};
    use std::time::{Duration, Instant};

    #[test]
    fn panel_motion_interpolates_and_retargets_mid_flight() {
        let start = Instant::now();
        let open = PanelMotion::start(0., 1., 1, start);
        assert_eq!(open.duration(), PANEL_TRANSITION);
        assert_eq!(open.progress(start), 0.);
        let mid = open.progress(start + PANEL_TRANSITION / 2);
        assert!(mid > 0.5 && mid < 1., "ease-out is past halfway: {mid}");
        assert_eq!(open.progress(start + PANEL_TRANSITION), 1.);

        // Reversing mid-flight starts from the live progress and shortens the travel.
        let close = PanelMotion::start(mid, 0., 2, start + PANEL_TRANSITION / 2);
        assert!(close.duration() < PANEL_TRANSITION);
        assert!((close.at(0.) - mid).abs() < 1e-6);
        assert_eq!(close.at(1.), 0.);
        assert_eq!(
            close.progress(start + PANEL_TRANSITION / 2 + Duration::from_secs(1)),
            0.
        );
    }

    #[test]
    fn five_backdrop_swatches_fit_inside_the_inspector_without_wrapping() {
        let inner = size::INSPECTOR - 2. * size::HAIRLINE - 2. * space::L;
        let row = 5. * size::SWATCH + 4. * space::S;
        assert!(row <= inner, "{row} > {inner}");
        assert!(
            inner - row <= space::S,
            "swatches should align closely with the full-width sliders: {inner} - {row}"
        );
    }

    #[test]
    fn look_page_fits_in_the_smallest_window_without_scrolling() {
        let body_line = (font::BODY * font::LEADING).round();
        let small_line = (font::SMALL * font::LEADING).round();
        let header = size::TOP_BAR;
        let backdrops = small_line + space::S + 2. * size::SWATCH + space::S;
        let slider = body_line + space::S + size::SLIDER;
        let frame = small_line + space::S + 3. * slider + 2. * space::M;
        let divider_gap = space::M + size::HAIRLINE + space::M;
        let total = 2. * size::HAIRLINE + header + 2. * space::L + backdrops + divider_gap + frame;
        assert!(
            total <= size::PANEL_MIN_H,
            "Look page ({total} px) exceeds PANEL_MIN_H ({})",
            size::PANEL_MIN_H
        );
    }

    #[test]
    fn resetting_a_page_only_touches_that_page() {
        use super::Page;
        use floe_core::{Background, Scene, Smoothing, dither::Rgba8};

        let mut scene = Scene::default();
        assert!(Page::ALL.iter().all(|p| p.is_default(&scene)));

        scene.padding = 0.08;
        scene.background = Background::Solid {
            color: Rgba8::rgb(0x2b2d31),
        };
        scene.cursor.smoothing = Smoothing::Off;
        scene.zoom.enabled = false;
        assert!(!Page::Look.is_default(&scene));
        assert!(!Page::Cursor.is_default(&scene));
        assert!(!Page::Zoom.is_default(&scene));

        Page::Look.reset(&mut scene);
        assert!(Page::Look.is_default(&scene));
        assert!(!Page::Cursor.is_default(&scene));
        assert!(!Page::Zoom.is_default(&scene));

        Page::Cursor.reset(&mut scene);
        assert!(Page::Cursor.is_default(&scene));
        assert!(!Page::Zoom.is_default(&scene));

        Page::Zoom.reset(&mut scene);
        assert!(Page::Zoom.is_default(&scene));
    }
}
