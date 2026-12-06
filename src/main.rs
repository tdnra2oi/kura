// Uncomment the line below when distributing release builds without a console window:
// #![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod model;
mod session;
mod workspace;

use app::KuraApp;
use gpui::{
    px, size, App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions,
};

fn main() {
    Application::new().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(1200.0), px(760.0)), cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: Some(TitlebarOptions {
                title: Some("Kura".into()),
                ..Default::default()
            }),
            ..Default::default()
        };

        cx.open_window(options, |_window, cx| cx.new(|cx| KuraApp::new(cx)))
            .expect("failed to open Kura main window");
    });
}
