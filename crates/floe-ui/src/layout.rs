//! The window's columns: the take list, the frame, the inspector and its rail side by
//! side, with the timeline across the bottom. Either panel folds away and the frame
//! takes its width; the rail stays. The window never gets smaller than all three need, so nothing has to stack
//! or overlap to fit.
use crate::design::size;
use gpui::{Pixels, Size, px};

/// A panel beside the frame that folds away, leaving its width to the frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Panel {
    /// The take list, on the left.
    Takes,
    /// The inspector, on the right.
    Inspector,
}

/// The panel a key press folds or unfolds: Ctrl+B (Cmd+B on macOS) the take list,
/// and with Alt the inspector, as editors fold their left and right side bars.
/// `secondary` is Ctrl, or Cmd on macOS.
pub(super) fn panel_for_key(key: &str, secondary: bool, alt: bool, shift: bool) -> Option<Panel> {
    if key != "b" || !secondary || shift {
        return None;
    }
    Some(if alt { Panel::Inspector } else { Panel::Takes })
}

/// The smallest window the studio lays out: both panels and the rail beside a frame
/// area of at least `size::FRAME_MIN_W` × `size::CANVAS_MIN`, the timeline under them.
pub fn min_window() -> Size<Pixels> {
    gpui::size(px(size::WINDOW_MIN_W), px(size::WINDOW_MIN_H))
}

// `crates/floe` opens the studio at 1280 × 720, which must not be below the minimum.
const _: () = assert!(size::WINDOW_MIN_W <= 1280. && size::WINDOW_MIN_H <= 720.);

#[cfg(test)]
mod tests {
    use super::{Panel, panel_for_key};
    use crate::design::{size, space};

    #[test]
    fn ctrl_b_folds_the_take_list_and_with_alt_the_inspector() {
        assert_eq!(panel_for_key("b", true, false, false), Some(Panel::Takes));
        assert_eq!(
            panel_for_key("b", true, true, false),
            Some(Panel::Inspector)
        );
        // B alone trims nothing and folds nothing; Shift is left for later use.
        assert_eq!(panel_for_key("b", false, false, false), None);
        assert_eq!(panel_for_key("b", false, true, false), None);
        assert_eq!(panel_for_key("b", true, false, true), None);
        assert_eq!(panel_for_key("n", true, true, false), None);
    }

    #[test]
    fn the_smallest_window_keeps_both_panels_and_the_rail_beside_the_narrowest_frame() {
        let panels = size::SIDEBAR + size::INSPECTOR + size::RAIL;
        let frame = size::WINDOW_MIN_W - panels - 5. * space::S;
        assert_eq!(frame, size::FRAME_MIN_W);
        assert_eq!(size::WINDOW_MIN_W, 1016.);
        // A 16:9 take fills the frame area's width at its smallest.
        assert_eq!(size::CANVAS_MIN, size::FRAME_MIN_W * 9. / 16.);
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
