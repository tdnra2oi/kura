#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod logging;
mod ui;

use crate::ui::app::KuraApp;
use crate::ui::icons::KuraAssets;
use gpui_kit::component::Theme;
use gpui_kit::{
    App, AppContext, Bounds, TaskExt, TitlebarOptions, WindowBounds, WindowOptions, px, size,
};

fn main() {
    let _logging_guard = logging::init();
    tracing::info!(version = env!("CARGO_PKG_VERSION"), "Starting Kura");

    gpui_kit::application()
        .with_assets(KuraAssets)
        .run(|cx: &mut App| {
            gpui_kit::init(cx);
            crate::ui::shortcuts::init(cx);
            Theme::sync_system_appearance(None, cx);

            let bounds = Bounds::centered(None, size(px(1200.0), px(760.0)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(TitlebarOptions {
                    title: Some("Kura".into()),
                    ..Default::default()
                }),
                ..Default::default()
            };

            gpui_kit::open_window(options, cx, |window, cx| {
                cx.new(|cx| KuraApp::new(window, cx))
            })
            .detach_and_log_err(cx);
        });

    tracing::info!("Kura exiting");
}
