#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
use exfa_desktop::{lang, pictures, settings, ui::{colors, Shell}};
use gpui_kit::*;
use std::path::PathBuf;

fn main() {
    // A folder on the command line is used once and not remembered.
    let given = std::env::args_os().nth(1).map(PathBuf::from);
    lang::set(settings::lang());
    gpui_kit::application().with_assets(assets::Assets).run(move |cx| {
        gpui_kit::init(cx);
        colors::apply(cx);
        pictures::start(cx);
        cx.on_window_closed(|cx, _| if cx.windows().is_empty() { cx.quit() }).detach();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(None, size(px(1600.), px(950.)), cx)),
            window_min_size: Some(size(px(1060.), px(600.))),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, move |window, cx| {
            window.set_window_title("EXFA");
            cx.new(|cx| Shell::new(given.or_else(settings::library_path), window, cx))
        }).detach_and_log_err(cx);
    });
}
