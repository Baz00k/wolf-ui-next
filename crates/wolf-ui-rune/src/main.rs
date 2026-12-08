//! Wolf UI on Rune — spike for issue #45. See ../README.md for the agent conventions.
#![allow(dead_code)] // spike: modules land in parallel

mod api;
mod audio;
mod dialogs;
mod domain;
mod fixtures;
mod focus;
mod images;
mod input;
mod scenes;
mod screens;
mod shell;
mod state;
mod theme;
mod ui;

use rune::{App, AppSpec};
use state::State;

fn main() {
    init_logging();
    // Wayland app_id, matching the Dioxus build, so compositor window rules can find us.
    rune::set_app_id("wolf-ui");

    let spec = AppSpec {
        scenes: scenes::SCENES,
        fonts: theme::FONTS,
        // Image cache waker: decode workers wake the window when an icon is ready.
        setup: Some(images::setup),
        families: (theme::FAMILY, "ui-monospace"),
        poll: Some(ui::toast::poll),
        ..AppSpec::new("Wolf UI", (1280.0, 720.0), State::default, |s, cx| {
            input::track_root(screens::view(s, cx))
        })
    };
    let app = App::new(spec);
    let handle = app.handle();

    // The launcher owns the whole display in production: full screen, no decorations, black.
    // Debug builds stay a 1280x720 window so snapshots and a dev desktop work.
    #[cfg(not(debug_assertions))]
    let app = app
        .window_options(rune::WindowOptions {
            borderless: true,
            resizable: false,
            ..rune::WindowOptions::default()
        })
        .full_screen(true);

    app.init(State::default)
        // Network, gamepad and audio start after the first frame; headless runs skip this.
        .on_key_capture(input::on_key_capture)
        .on_key_up_capture(input::on_key_up_capture)
        .on_ready(move |_| state::start_services(handle.clone()))
        .run();
}

fn init_logging() {
    use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};
    let env_filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new("wolf_ui_rune=info,wolf_api=info"));
    tracing_subscriber::registry()
        .with(env_filter)
        .with(fmt::layer().with_target(true))
        .init();
}
