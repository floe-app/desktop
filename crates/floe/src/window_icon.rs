//! Windows title bar, taskbar and Alt+Tab icons.
//!
//! The `.exe` icon only covers Explorer. GPUI registers its window class with one
//! `LR_DEFAULTSIZE` (32 px at 100 %) copy of icon resource 1 and no small icon, so the
//! shell scales that single bitmap for the title bar and the taskbar, and some shells
//! show the generic application icon instead. Send both sizes for the window's DPI.
//! Every size comes from the multi-resolution `assets/floe.ico` linked by `build.rs`.
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use windows_sys::Win32::{
    Foundation::{HWND, LPARAM, WPARAM},
    System::LibraryLoader::GetModuleHandleW,
    UI::{
        HiDpi::{GetDpiForWindow, GetSystemMetricsForDpi},
        WindowsAndMessaging::{
            ICON_BIG, ICON_SMALL, IMAGE_ICON, LR_DEFAULTCOLOR, LoadImageW, SM_CXICON, SM_CXSMICON,
            SendMessageW, WM_SETICON,
        },
    },
};

/// Resource ID of the icon group in `assets/floe.rc`.
const ICON_RESOURCE: u16 = 1;

/// Big (taskbar, Alt+Tab) and small (title bar) icons for `window` at its current DPI.
/// Failure leaves GPUI's class icon in place; the window still opens.
pub fn apply(window: &impl HasWindowHandle) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(win32) = handle.as_raw() else {
        return;
    };
    let hwnd = win32.hwnd.get() as HWND;
    // SAFETY: `hwnd` is the live window GPUI just created on this thread. The icons
    // are loaded from this executable's resources and intentionally live as long as
    // the process: the window keeps using them and Floe has one main window.
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        let dpi = match GetDpiForWindow(hwnd) {
            0 => 96,
            dpi => dpi,
        };
        for (slot, metric) in [(ICON_BIG, SM_CXICON), (ICON_SMALL, SM_CXSMICON)] {
            let size = GetSystemMetricsForDpi(metric, dpi);
            let icon = LoadImageW(
                module,
                ICON_RESOURCE as usize as *const u16, // MAKEINTRESOURCEW
                IMAGE_ICON,
                size,
                size,
                LR_DEFAULTCOLOR,
            );
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, slot as WPARAM, icon as LPARAM);
            }
        }
    }
}
