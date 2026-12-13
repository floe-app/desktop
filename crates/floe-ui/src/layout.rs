//! The window's columns: the take list, the frame and the inspector side by side, with
//! the timeline across the bottom. Either panel folds away and the frame takes its
//! width. The window never gets smaller than all three need, so nothing has to stack
//! or overlap to fit.
use crate::design::size;
use gpui::{Pixels, Size, px};

/// The smallest window the studio lays out: both panels open beside a frame area of
/// at least `size::FRAME_MIN_W` × `size::CANVAS_MIN`, the timeline under them.
pub fn min_window() -> Size<Pixels> {
    gpui::size(px(size::WINDOW_MIN_W), px(size::WINDOW_MIN_H))
}

// `crates/floe` opens the studio at 1280 × 720, which must not be below the minimum.
const _: () = assert!(size::WINDOW_MIN_W <= 1280. && size::WINDOW_MIN_H <= 720.);

#[cfg(test)]
mod tests {
    use crate::design::{size, space};

    #[test]
    fn the_smallest_window_keeps_both_panels_beside_the_narrowest_frame() {
        let frame = size::WINDOW_MIN_W - size::SIDEBAR - size::INSPECTOR - 4. * space::S;
        assert_eq!(frame, size::FRAME_MIN_W);
        assert_eq!(size::WINDOW_MIN_W, 960.);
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
