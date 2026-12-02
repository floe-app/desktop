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

#[cfg(windows)]
pub(super) use platform::{PhysicalCoordinates, PointerSampler};

#[cfg(windows)]
mod platform {
    use super::Desktop;
    use std::ffi::c_void;
    #[repr(C)]
    struct Point {
        x: i32,
        y: i32,
    }
    /// `VK_LBUTTON`, the virtual-key code of the left mouse button.
    const VK_LBUTTON: i32 = 0x01;
    /// `DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2`, a pseudo-handle that Windows defines as -4.
    const PER_MONITOR_AWARE_V2: isize = -4;
    #[link(name = "user32")]
    unsafe extern "system" {
        fn GetPhysicalCursorPos(point: *mut Point) -> i32;
        fn GetAsyncKeyState(button: i32) -> i16;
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
        left: bool,
        bounds: Desktop,
    }
    impl PointerSampler {
        pub fn new(monitor: &crate::Monitor) -> Self {
            // SAFETY: GetAsyncKeyState takes the VK_LBUTTON constant.
            unsafe {
                Self {
                    left: GetAsyncKeyState(VK_LBUTTON) < 0,
                    bounds: Desktop {
                        left: monitor.left,
                        top: monitor.top,
                        width: monitor.width as i32,
                        height: monitor.height as i32,
                    },
                }
            }
        }
        pub fn sample(&mut self) -> Option<(f32, f32, bool)> {
            let mut pos = Point { x: 0, y: 0 };
            // SAFETY: valid stack output pointer; only the high bit of VK_LBUTTON is read.
            let (ok, down) = unsafe {
                (
                    GetPhysicalCursorPos(&mut pos) != 0,
                    GetAsyncKeyState(VK_LBUTTON) < 0,
                )
            };
            let edge = down && !self.left;
            self.left = down;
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
