#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
use gpui::{App, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
mod cannot_start;
#[cfg(windows)]
mod window_icon;

/// Desktop entry name (`packaging/linux/app.floe.desktop.desktop`). GPUI sends it as the
/// Wayland `app_id` and as both X11 `WM_CLASS` strings, which `StartupWMClass` matches.
const APP_ID: &str = "app.floe.desktop";

/// X11 window managers read `_NET_WM_ICON` when no installed desktop entry matches,
/// e.g. for the portable tar.gz. Wayland and the other platforms ignore it.
#[cfg(all(unix, not(target_os = "macos")))]
fn x11_icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    let png = include_bytes!("../../../packaging/icons/floe-128.png");
    image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .ok()
        .map(|icon| std::sync::Arc::new(icon.into_rgba8()))
}
#[cfg(not(all(unix, not(target_os = "macos"))))]
fn x11_icon() -> Option<std::sync::Arc<image::RgbaImage>> {
    None
}

fn main() {
    // Lets packages and scripts check an install without opening a window.
    let mut args = std::env::args().skip(1);
    if args.any(|arg| arg == "--version" || arg == "-V") {
        println!("floe {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    cannot_start::check_display();
    cannot_start::watch();
    gpui::application()
        .with_assets(floe_ui::Assets)
        .run(|cx: &mut App| {
            gpui::init(cx);
            floe_ui::init(cx);
            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit()
                }
            })
            .detach();
            let bounds = Bounds::centered(None, size(px(1280.), px(720.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                window_min_size: Some(size(px(550.), px(430.))),
                titlebar: Some(TitlebarOptions {
                    title: Some("Floe".into()),
                    ..Default::default()
                }),
                app_id: Some(APP_ID.into()),
                icon: x11_icon(),
                ..Default::default()
            };
            // The Kit wraps the studio in a Base Root, which hosts dialogs, tooltips and
            // notifications for GPUI Kit components.
            // Without a window, as without a working graphics driver, nothing else
            // can explain the problem: the system shows why Floe could not start.
            #[cfg_attr(not(windows), allow(unused_variables))]
            let (window, _studio) = gpui::open_window(options, cx, |window, cx| {
                cx.new(|cx| floe_ui::Studio::new(window, cx))
            })
            .unwrap_or_else(|e| cannot_start::window_failed(e));
            cannot_start::opened();
            #[cfg(windows)]
            window
                .update(cx, |_, window, _| window_icon::apply(&*window))
                .ok();
            cx.activate(true);
        });
}
