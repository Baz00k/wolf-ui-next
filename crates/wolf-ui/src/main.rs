//! Wolf UI: the launcher shown in a Moonlight session, built on Rune.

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
    // Wayland app_id, so compositor window rules can find us.
    rune::set_app_id("wolf-ui");

    let app = app(AppSpec {
        fonts: theme::FONTS,
        // Image cache waker: decode workers wake the window when an icon is ready.
        setup: Some(images::setup),
        families: (theme::FAMILY, theme::MONO_FALLBACK),
        ..spec(session_size(), State::default)
    });
    let handle = app.handle();
    let services = handle.clone();

    // Wolf UI only ever runs inside Wolf's own Wayland compositor: always full screen, no
    // decorations. Headless snapshots/tests still use their own `--size`.
    let mut window = rune::WindowOptions::default();
    window.borderless = true;
    let app = app
        .window_options(window)
        // On Wayland winit sends xdg_toplevel.set_fullscreen before the first commit, which is
        // what Wolf's compositor needs to show the window (it only shows fullscreen toplevels).
        .full_screen(true);

    app.init(move || state::initial_state(handle))
        // Network, gamepad and audio start after the first frame; headless runs skip this.
        .on_ready(state::on_ready(services))
        .run();
}

/// The routed app's spec: the root view and the one poll hook. Dev builds add the scenes
/// (`--scene <name>`) and the poll that feeds their scene-only data.
pub(crate) fn spec(size: (f32, f32), init: fn() -> State) -> AppSpec<State> {
    let spec = AppSpec {
        poll: Some(state::poll),
        ..AppSpec::new("Wolf UI", size, init, root_view)
    };
    #[cfg(any(test, feature = "dev-scenes"))]
    let spec = AppSpec {
        scenes: dev::SCENES,
        poll: Some(dev::poll),
        ..spec
    };
    spec
}

/// `spec` as an app, with the key capture hooks every keyboard, remote and gamepad press goes
/// through. `main` adds the window and services on top; headless tests drive exactly this.
pub(crate) fn app(spec: AppSpec<State>) -> App<State> {
    App::new(spec)
        .on_key_capture(input::on_key_capture)
        .on_key_up_capture(input::on_key_up_capture)
}

/// The production root: the routed screens inside the root input tracker (pointer presses, hover
/// focus, the mouse Back button). Headless tests drive this exact view.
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

const DEFAULT_LOG_FILTER: &str = "wolf_ui=info,wolf_api=info,wolf_ui_core=info";

fn init_logging() {
    use tracing_subscriber::{EnvFilter, fmt, layer::SubscriberExt, util::SubscriberInitExt};
    let env_filter =
        EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new(DEFAULT_LOG_FILTER));
    tracing_subscriber::registry()
        .with(env_filter)
        .with(fmt::layer().with_target(true))
        .init();
}

#[cfg(test)]
mod tests {
    use std::io;
    use std::sync::{Arc, Mutex};

    use tracing_subscriber::EnvFilter;
    use tracing_subscriber::fmt::MakeWriter;
    use tracing_subscriber::layer::SubscriberExt;

    use super::DEFAULT_LOG_FILTER;

    #[derive(Clone, Default)]
    struct Buffer(Arc<Mutex<Vec<u8>>>);

    struct BufferWriter(Arc<Mutex<Vec<u8>>>);

    impl io::Write for BufferWriter {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.0
                .lock()
                .expect("log buffer lock")
                .extend_from_slice(bytes);
            Ok(bytes.len())
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    impl<'a> MakeWriter<'a> for Buffer {
        type Writer = BufferWriter;

        fn make_writer(&'a self) -> Self::Writer {
            BufferWriter(Arc::clone(&self.0))
        }
    }

    #[test]
    fn default_log_filter_keeps_core_input_warnings() {
        let buffer = Buffer::default();
        let subscriber = tracing_subscriber::registry()
            .with(EnvFilter::new(DEFAULT_LOG_FILTER))
            .with(
                tracing_subscriber::fmt::layer()
                    .with_ansi(false)
                    .with_writer(buffer.clone()),
            );

        tracing::subscriber::with_default(subscriber, || {
            tracing::warn!(
                target: "wolf_ui_core::input::gamepad",
                "gamepad input unavailable"
            );
        });

        let output = String::from_utf8(buffer.0.lock().expect("log buffer lock").clone())
            .expect("log output is UTF-8");
        assert!(
            output.contains("gamepad input unavailable"),
            "default filter dropped a core input warning: {output:?}"
        );
    }
}
