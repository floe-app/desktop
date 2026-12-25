//! The frame, rail and optional inspector sit above a full-width timeline.
use crate::design::size;
use gpui::{Pixels, Size, px};

/// The window always fits the inspector, frame, transport and timeline.
pub fn min_window() -> Size<Pixels> {
    gpui::size(px(size::WINDOW_MIN_W), px(size::WINDOW_MIN_H))
}

// `crates/floe` opens the studio at 1280 × 720, which must not be below the minimum.
const _: () = assert!(size::WINDOW_MIN_W <= 1280. && size::WINDOW_MIN_H <= 720.);

#[cfg(test)]
mod tests {
    use crate::design::{size, space};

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
