//! The frame, rail and optional inspector sit above a full-width timeline.
use crate::{Activity, design::size};
use gpui::{Pixels, Size, px};

/// The presence of a project decides which controls are mounted and which
/// shortcuts work. Capture takes precedence over a previously open project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Screen {
    Restoring { show_status: bool },
    Start,
    Capture,
    Editor,
}

impl Screen {
    pub fn for_state(project_open: bool, activity: &Activity) -> Self {
        match activity {
            Activity::Restoring { show_status } => Self::Restoring {
                show_status: *show_status,
            },
            Activity::Recording(..) => Self::Capture,
            _ if project_open => Self::Editor,
            _ => Self::Start,
        }
    }
}

/// The window always fits the inspector, frame, transport and timeline.
pub fn min_window() -> Size<Pixels> {
    gpui::size(px(size::WINDOW_MIN_W), px(size::WINDOW_MIN_H))
}

// `crates/floe` opens the studio at 1280 × 720, which must not be below the minimum.
const _: () = assert!(size::WINDOW_MIN_W <= 1280. && size::WINDOW_MIN_H <= 720.);

#[cfg(test)]
mod tests {
    use super::{Activity, Screen};
    use crate::design::{size, space};

    #[test]
    fn startup_never_mounts_the_launcher_before_discovery_finishes() {
        for show_status in [false, true] {
            let scan = Activity::Restoring { show_status };
            assert_eq!(
                Screen::for_state(false, &scan),
                Screen::Restoring { show_status }
            );
        }
        assert_eq!(Screen::for_state(true, &Activity::Idle), Screen::Editor);
        assert_eq!(Screen::for_state(false, &Activity::Idle), Screen::Start);
    }

    #[test]
    fn the_folder_picker_keeps_the_screen_that_opened_it() {
        assert_eq!(Screen::for_state(false, &Activity::Opening), Screen::Start);
        assert_eq!(Screen::for_state(true, &Activity::Opening), Screen::Editor);
    }

    #[test]
    fn the_frame_uses_all_the_space_to_the_left_of_the_rail() {
        let frame = size::WINDOW_MIN_W - size::INSPECTOR - size::RAIL - 4. * space::S;
        assert_eq!(frame, size::FRAME_MIN_W);
        assert_eq!(size::WINDOW_MIN_W, 1000.);
        assert_eq!(frame, 664.);
    }

    #[test]
    fn the_smallest_window_leaves_the_frame_and_transport_row_in_view() {
        // The frame column: its top gap, the frame, the gap and the transport row.
        let column = space::S + size::CANVAS_MIN + space::S + size::ACTION_BAR;
        let between = size::WINDOW_MIN_H - size::TOP_BAR - size::TIMELINE;
        assert_eq!(between, size::PANEL_MIN_H);
        assert!(column <= between, "{column} > {between}");
        assert_eq!(size::WINDOW_MIN_H, 600.);
    }
}
