// Uncomment the line below when distributing release builds without a console window:
// #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod core;
mod ui;

use crate::ui::app::KuraApp;
use gpui_kit::{
    px, size, App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions,
};

fn main() {
    gpui_kit::application()
        .with_assets(gpui_kit::assets::Assets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);

            let bounds = Bounds::centered(None, size(px(1200.0), px(760.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Kura".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            gpui_kit::open_window(options, cx, |_window, cx| cx.new(KuraApp::new))
                .detach_and_log_err(cx);
        });
}
