//! Wolf UI on Rune — spike for issue #45. See ../README.md for the agent conventions.

mod api;
mod audio;
#[cfg(test)]
mod background_tests;
#[cfg(any(test, feature = "dev-scenes"))]
mod dev;
mod dialogs;
mod domain;
mod env;
mod focus;
mod image_cache;
mod images;
mod input;
#[cfg(test)]
mod integration_tests;
#[cfg(test)]
mod live_tests;
#[cfg(test)]
mod mock_wolf;
#[cfg(test)]
mod parity_tests;
mod permissions;
mod preferences;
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
        fonts: theme::FONTS,
        // Image cache waker: decode workers wake the window when an icon is ready.
        setup: Some(images::setup),
        families: (theme::FAMILY, theme::MONO_FALLBACK),
        poll: Some(state::poll),
        ..AppSpec::new("Wolf UI", session_size(), State::default, root_view)
    };
    // `--scene <name>` and the showcase screens: dev builds only (`scripts/run.sh`).
    #[cfg(any(test, feature = "dev-scenes"))]
    let spec = AppSpec {
        scenes: dev::SCENES,
        poll: Some(dev::poll),
        ..spec
    };
    let app = App::new(spec);
    let handle = app.handle();
    let services = handle.clone();

    // Wolf UI only ever runs inside Wolf's own Wayland compositor: always full screen, no
    // decorations. Headless snapshots/tests still use their own `--size`.
    let app = app
        .window_options(rune::WindowOptions {
            borderless: true,
            ..rune::WindowOptions::default()
        })
        // On Wayland winit sends xdg_toplevel.set_fullscreen before the first commit, which is
        // what Wolf's compositor needs to show the window (it only shows fullscreen toplevels).
        .full_screen(true);

    app.init(move || state::initial_state(handle))
        // Network, gamepad and audio start after the first frame; headless runs skip this.
        .on_key_capture(input::on_key_capture)
        .on_key_up_capture(input::on_key_up_capture)
        .on_ready(state::on_ready(services))
        .run();
}

/// The production root: the routed screens inside the root input tracker (pointer presses, hover
/// focus, the mouse Back button). Tests that prove input parity build this exact view.
pub(crate) fn root_view(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
    input::track_root(screens::view(s, cx))
}

/// The Moonlight session's resolution, which Wolf exports to every app it starts. Wolf's
/// compositor answers our fullscreen request with a 0x0 configure ("client decides"), and Rune
/// then keeps its initial size, so start at the session size.
fn session_size() -> (f32, f32) {
    let dim = |name: &str, fallback: f32| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|v| *v > 0.0)
            .unwrap_or(fallback)
    };
    (
        dim("GAMESCOPE_WIDTH", 1920.0),
        dim("GAMESCOPE_HEIGHT", 1080.0),
    )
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
