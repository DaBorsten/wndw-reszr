#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod acrylic;
mod app;
mod geometry;
mod i18n;
mod input;
mod settings;
mod theme;
mod ui;
mod win;

use gpui::{
    App, AppContext, Bounds, TitlebarOptions, WindowBackgroundAppearance, WindowBounds,
    WindowOptions, px, size,
};

use app::{EDITOR_MIN_WIDTH, Resizer, SIDEBAR_MIN_WIDTH};
use i18n::Lang;
use settings::Settings;

pub const APP_NAME: &str = "Wndw Reszr";

fn main() {
    gpui_platform::application().run(|cx: &mut App| {
        theme::load_fonts(cx);
        input::bind_keys(cx);
        ui::bind_keys(cx);

        // Auf kleinen oder stark skalierten Bildschirmen bleibt Platz für die Taskleiste.
        let room = cx.primary_display().map_or(px(f32::MAX), |d| d.bounds().size.height - px(80.0));
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(1040.0), px(860.0).min(room)),
                cx,
            ))),
            window_min_size: Some(size(px(SIDEBAR_MIN_WIDTH + EDITOR_MIN_WIDTH), px(420.0 + ui::TITLEBAR))),
            titlebar: Some(TitlebarOptions {
                title: Some(APP_NAME.into()),
                // Die eigene Titelleiste in `ui.rs` liegt auf demselben getönten Acryl.
                appears_transparent: true,
                ..Default::default()
            }),
            // Hält den Fenstergrund durchsichtig. GPUI kennt Acryl nicht, `win::set_acrylic`
            // tauscht das Material danach aus.
            window_background: WindowBackgroundAppearance::MicaBackdrop,
            ..Default::default()
        };
        let opening = cx.open_window(options, |window, cx| {
            cx.new(|cx| Resizer::new(Settings::load(), window, cx))
        });
        cx.spawn(async move |cx| {
            // Ohne Konsole bliebe ein Fehler beim Start unsichtbar.
            if let Err(err) = opening.await {
                let t = Lang::system().texts();
                win::error_box(APP_NAME, &format!("{}\n\n{err}", t.start_failed));
                cx.update(|cx| cx.quit());
            }
        })
        .detach();
        cx.activate(true);
    });
}
