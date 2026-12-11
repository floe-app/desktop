//! The cursor's coordinate system is the physical virtual desktop, never the
//! (possibly rescaled) encoder output or the current monitor's logical bounds.
#[derive(Clone, Copy)]
struct Desktop {
    left: i32,
    top: i32,
    width: i32,
    height: i32,
}

impl Desktop {
    fn normalize(self, x: i32, y: i32) -> Option<(f32, f32)> {
        if self.width < 2
            || self.height < 2
            || !(0..self.width).contains(&x.saturating_sub(self.left))
            || !(0..self.height).contains(&y.saturating_sub(self.top))
        {
            return None;
        }
        let axis = |pixel: i32, origin, length: i32| {
            pixel.saturating_sub(origin).clamp(0, length - 1) as f32 / (length - 1) as f32
        };
        Some((
            axis(x, self.left, self.width),
            axis(y, self.top, self.height),
        ))
    }
}

/// Whether a button was pressed since the last poll, from whether it was down then
/// and its `GetAsyncKeyState` now: the high bit says it is down, the low bit that it
/// went down since the previous call. The low bit catches a tap that starts and ends
/// between two polls; the high bit still counts a press when another program has
/// already read the low bit.
fn pressed(was_down: bool, state: i16) -> bool {
    state & 1 != 0 || (state < 0 && !was_down)
}

#[cfg(windows)]
pub(super) use platform::{PhysicalCoordinates, PointerSampler};

#[cfg(windows)]
mod platform {
    use super::{Desktop, pressed};
    use std::ffi::c_void;
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    /// `VK_LBUTTON` and `VK_RBUTTON`, the virtual-key codes of the physical left and
    /// right mouse buttons.
    const VK_LBUTTON: i32 = 0x01;
    const VK_RBUTTON: i32 = 0x02;
    /// `SM_SWAPBUTTON`: non-zero when the primary button is the physical right one.
    const SM_SWAPBUTTON: i32 = 23;
    /// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`, a pseudo-handle that Windows defines as -4.
    const PER_MONITOR_AWARE_V2: isize = -4;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetPhysicalCursorPos(point: *mut Point) -> i32;
        fn GetAsyncKeyState(button: i32) -> i16;
        fn GetSystemMetrics(index: i32) -> i32;
        fn SetThreadDpiAwarenessContext(value: *mut c_void) -> *mut c_void;
    }
    pub(crate) struct PhysicalCoordinates(*mut c_void);
    impl PhysicalCoordinates {
        pub fn enter() -> Self {
            // SAFETY: a documented awareness context. The guard restores the calling thread.
            Self(unsafe { SetThreadDpiAwarenessContext(PER_MONITOR_AWARE_V2 as *mut c_void) })
        }
    }
    pub(crate) struct PointerSampler {
        /// The primary button was down at the last poll.
        down: bool,
        /// Virtual-key code of the physical button that is primary: the left one,
        /// or the right one when the buttons are swapped for the left hand.
        primary: i32,
        bounds: Desktop,
    }
    impl PointerSampler {
        pub fn new(monitor: &crate::Monitor) -> Self {
            // GetAsyncKeyState reads physical buttons, so a swapped mouse clicks with
            // the right one.
            // SAFETY: GetSystemMetrics takes a documented index and has no other input.
            let swapped = unsafe { GetSystemMetrics(SM_SWAPBUTTON) } != 0;
            let primary = if swapped { VK_RBUTTON } else { VK_LBUTTON };
            // SAFETY: GetAsyncKeyState takes a virtual-key constant. This call also
            // clears the low bit, so a press before the recording is not counted.
            let down = unsafe { GetAsyncKeyState(primary) } < 0;
            Self {
                down,
                primary,
                bounds: Desktop {
                    left: monitor.left,
                    top: monitor.top,
                    width: monitor.width as i32,
                    height: monitor.height as i32,
                },
            }
        }
        pub fn sample(&mut self) -> Option<(f32, f32, bool)> {
            let mut pos = Point { x: 0, y: 0 };
            // SAFETY: valid stack output pointer and a virtual-key constant.
            let (ok, state) = unsafe {
                (
                    GetPhysicalCursorPos(&mut pos) != 0,
                    GetAsyncKeyState(self.primary),
                )
            };
            let edge = pressed(self.down, state);
            self.down = state < 0;
            if !ok {
                return None;
            }
            let (x, y) = self.bounds.normalize(pos.x, pos.y)?;
            Some((x, y, edge))
        }
    }
    impl Drop for PhysicalCoordinates {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: previous is the context returned for this thread by new().
                unsafe {
                    SetThreadDpiAwarenessContext(self.0);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_press_counts_once_and_a_tap_between_polls_still_counts() {
        const DOWN: i16 = i16::MIN;
        // Pressed since the last poll and still held.
        assert!(pressed(false, DOWN | 1));
        // Still held: no new press.
        assert!(!pressed(true, DOWN));
        // Up and down again between two polls of a held button.
        assert!(pressed(true, DOWN | 1));
        // Pressed and released between two polls.
        assert!(pressed(false, 1));
        // Another program read the low bit first: the held button still counts once.
        assert!(pressed(false, DOWN));
        assert!(!pressed(false, 0));
    }
    #[test]
    fn pointer_keeps_both_ends_and_the_monitor_boundary_after_scaling() {
        let desktop = Desktop {
            left: -1920,
            top: -1080,
            width: 3840,
            height: 2160,
        };
        assert_eq!(desktop.normalize(-1920, -1080), Some((0., 0.)));
        assert_eq!(desktop.normalize(1919, 1079), Some((1., 1.)));
        assert_eq!(
            desktop.normalize(0, 0),
            Some((1920. / 3839., 1080. / 2159.))
        );
        assert_eq!(desktop.normalize(i32::MAX, i32::MIN), None);
        assert!(
            Desktop {
                width: 0,
                ..desktop
            }
            .normalize(0, 0)
            .is_none()
        );
    }
}
