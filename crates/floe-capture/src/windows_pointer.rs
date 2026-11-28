//! All Win32 calls live here and are used only on the active recording thread.
use std::ffi::c_void;
#[repr(C)]
struct Point {
    x: i32,
    y: i32,
}
#[link(name = "user32")]
unsafe extern "system" {
    fn GetCursorPos(point: *mut Point) -> i32;
    fn GetSystemMetrics(index: i32) -> i32;
    fn GetAsyncKeyState(button: i32) -> i16;
    fn SetThreadDpiAwarenessContext(value: *mut c_void) -> *mut c_void;
}
/// Uses physical desktop pixels, including monitors with negative origins.
pub struct PointerSampler {
    previous: *mut c_void,
    left: bool,
    bounds: (i32, i32, i32, i32),
}
impl PointerSampler {
    pub fn new() -> Self {
        // SAFETY: -4 is the Win32 pseudo-handle PER_MONITOR_AWARE_V2. Restore on this same thread.
        unsafe {
            Self {
                previous: SetThreadDpiAwarenessContext(-4isize as *mut c_void),
                left: GetAsyncKeyState(1) < 0,
                bounds: (
                    GetSystemMetrics(76),
                    GetSystemMetrics(77),
                    GetSystemMetrics(78),
                    GetSystemMetrics(79),
                ),
            }
        }
    }
    pub fn sample(&mut self) -> Option<(f32, f32, bool)> {
        let mut pos = Point { x: 0, y: 0 };
        // SAFETY: valid stack output pointer; only the high bit of VK_LBUTTON is read.
        let (ok, down) = unsafe { (GetCursorPos(&mut pos) != 0, GetAsyncKeyState(1) < 0) };
        let edge = down && !self.left;
        self.left = down;
        let (x, y, w, h) = self.bounds;
        if !ok || w < 2 || h < 2 {
            return None;
        }
        Some((
            ((pos.x - x) as f32 / (w - 1) as f32).clamp(0., 1.),
            ((pos.y - y) as f32 / (h - 1) as f32).clamp(0., 1.),
            edge,
        ))
    }
}
impl Drop for PointerSampler {
    fn drop(&mut self) {
        if !self.previous.is_null() {
            unsafe {
                SetThreadDpiAwarenessContext(self.previous);
            }
        }
    }
}
