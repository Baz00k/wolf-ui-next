//! Root view and per-screen views. Routing = match on `State::screen`.
pub mod apps;
pub mod image_updates;
pub mod profiles;
pub mod settings;

use rune::tok::type_;
use rune::{Cx, El, col, text};

use crate::state::{Screen, State};

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    crate::theme::apply(cx);
    let body = match &s.screen {
        Screen::Profiles => profiles::view(s, cx),
        Screen::ProfileApps { profile_id } => apps::view(s, profile_id, cx),
        Screen::Settings => settings::view(s, cx),
        Screen::SettingsImageUpdates => image_updates::view(s, cx),
        Screen::FixturesDump => crate::domain::fixtures_dump::view(s, cx),
        Screen::Images => crate::images::demo_view(s, cx),
        // Focus-agent proof scene: spatial focus grid (see `focus::demo_view`).
        Screen::FocusGrid => crate::focus::demo_view(s, cx),
        Screen::Primitives => crate::ui::scene::view(s, cx),
        // Dialogs agent proof scene (temporary route; the shell will draw `dialogs::view` over
        // every screen instead).
        Screen::Dialogs => crate::dialogs::scene::scene_view(s, cx),
    };
    col().w_full().h_full().fill(rune::Color::BLACK).child(body).child(crate::ui::toast::viewport(s))
}

/// Back / Escape / gamepad B on the current screen: close the top dialog, else go up a level.
/// OWNER: wave-2 shell agent.
pub fn on_back(_s: &mut State, _tx: &mut rune::Tx) -> bool { false }

/// The one way to change screens: starts/stops per-screen domain work (e.g.
/// `domain::open_profile_apps` / `close_profile_apps`), then `focus::on_screen_changed`.
/// OWNER: wave-2 shell agent.
pub fn navigate(s: &mut State, _tx: &mut rune::Tx, to: Screen) { s.screen = to; }

/// Placeholder until a screen is implemented.
pub fn todo_screen(name: &str) -> El {
    col().w_full().h_full().center().child(text(name.to_owned()).font(type_::TITLE).color(rune::Color::WHITE))
}
