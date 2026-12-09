//! Root view and per-screen views. Routing = match on `State::screen`.
pub mod apps;
pub mod image_updates;
pub mod profiles;
pub mod settings;

use rune::{Cx, El, col};

use crate::state::{Screen, State};

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    crate::theme::apply(cx, &s.zoom);
    let body = match &s.screen {
        Screen::Profiles => profiles::view(s, cx),
        Screen::ProfileApps { profile_id } => apps::view(s, profile_id, cx),
        Screen::Settings => settings::view(s, cx),
        Screen::FixturesDump => crate::fixtures::dump_view(s, cx),
        Screen::Images => crate::images::demo_view(s, cx),
        // Focus-agent proof scene: spatial focus grid (see `focus::demo_view`).
        Screen::FocusGrid => crate::focus::demo_view(s, cx),
        Screen::Primitives => crate::ui::scene::view(s, cx),
        Screen::PrimitivesToasts => crate::ui::scene::view_toasts(s, cx),
        Screen::PrimitivesStatus => crate::ui::scene::view_status(s, cx),
        Screen::PrimitivesSkeletons => crate::ui::scene::view_skeletons(s, cx),
        Screen::PrimitivesProgress => crate::ui::scene::view_progress(s, cx),
        Screen::Icons => crate::ui::scene::view_icons(s, cx),
    };

    // The app frame goes around the routed body; dialogs and toasts paint above it.
    // The open dialog is handed to the frame so it can be stacked between the screen body and
    // the shell footer: Dioxus gives the footer `z-500` (above a dialog's `z-100`) so its hints
    // stay readable over the scrim. Toasts stay last (`z-1000`).
    let overlays = crate::dialogs::view(s, cx).into_iter().collect();
    let root = col()
        .key("screen/root")
        .w_full()
        .h_full()
        .fill(rune::Color::BLACK)
        .child(crate::shell::frame(s, body, cx, overlays));
    let root = crate::input::pointer_cursor(s, cx, root);

    root.child(crate::ui::toast::viewport(s))
}

/// Back / Escape / gamepad B on the current screen: back out of the open dialog (one step, or
/// closed from its top level), else go up a level.
pub fn on_back(s: &mut State, tx: &mut rune::Tx) -> bool {
    if crate::dialogs::back(s, tx) {
        return true;
    }

    let to = match &s.screen {
        Screen::ProfileApps { .. } => Screen::Profiles,
        // Settings is one page opened from the profiles cog: Back always returns there.
        Screen::Settings => Screen::Profiles,
        // Profiles is the root; debug/scene screens do not participate in app navigation.
        _ => return false,
    };
    navigate(s, tx, to);
    true
}

/// Menu / gamepad Y / F: the apps screen focuses its sort filter (Dioxus `Menu`); nothing else
/// owns a menu action.
pub fn on_menu(s: &mut State, tx: &mut rune::Tx) -> bool {
    match s.screen {
        Screen::ProfileApps { .. } => apps::focus_filter(s, tx),
        _ => false,
    }
}

/// PageUp (-1) / PageDown (+1): the apps screen pages its grid viewport; every other screen pages
/// the viewport nearest the focused element, like `scrollPage` in the browser app.
pub fn on_page(s: &mut State, tx: &mut rune::Tx, pages: i32) -> bool {
    match s.screen {
        Screen::ProfileApps { .. } => apps::page(s, tx, pages),
        _ => crate::focus::page(s, tx, pages),
    }
}

/// The one way to change screens: starts the new screen's loads, then applies the screen-entry
/// focus policy (`focus::screen_entered`). Live Wolf events need nothing here: one listener runs for the whole
/// app (`domain::events`).
pub fn navigate(s: &mut State, tx: &mut rune::Tx, to: Screen) {
    if s.screen == to {
        return;
    }
    // Settings exists only with an admin grant; without one there is no cog and no page.
    if to == Screen::Settings && !s.domain.permissions.any() {
        tracing::warn!("settings requested with no permissions granted (WOLF_UI_SETTINGS)");
        return;
    }

    // Remember where focus actually is before the screen changes. Pointer presses focus through
    // Rune without going through `focus::land`, so without this Back would restore the last
    // D-pad position instead of the card the user clicked. A dialog's control never becomes the
    // screen's remembered focus. Recorded synchronously: a deferred snapshot read would run after
    // `s.screen` changed and file the outgoing card under the new screen.
    if s.dialogs.open.is_none()
        && let Some(key) = tx
            .focused()
            .map(str::to_owned)
            .or_else(|| s.focus.current().map(str::to_owned))
    {
        crate::focus::remember(s, key);
    }
    // A dialog belongs to the screen it was opened from.
    let _ = crate::dialogs::close(s, tx);

    s.screen = to;
    // The snapshot still describes the screen being left. Drop it before anything can resolve an
    // arrow from those rects: the gamepad can deliver the next direction before the new screen
    // has laid out (faster than the shell's first-layout hook places its entry focus).
    crate::focus::invalidate_snapshot(s);
    // Starting a screen runs the same domain work its Dioxus route did.
    match &s.screen {
        Screen::ProfileApps { profile_id } => {
            let profile_id = profile_id.clone();
            // The Dioxus route remounts `ProfileApps` on every visit: sort, focus and scroll
            // start fresh instead of inheriting the previous visit.
            apps::prepare_entry(s);
            crate::domain::load_apps(s, &profile_id);
        }
        Screen::Profiles => crate::domain::load_profiles(s),
        Screen::Settings => settings::on_enter(s, tx),
        _ => {}
    }

    // A remembered control is restored right here: that needs no geometry, so the next key in a
    // gamepad burst already continues from it and the first frame after Back shows its ring.
    // Otherwise the entry focus is owed to the shell's first-layout hook: at this point the new
    // elements exist but have no rects. Scene screens have no shell hook and place it now.
    crate::focus::screen_entered(s, tx);
    if !crate::shell::has_chrome(&s.screen) {
        crate::focus::resolve_entry(s, tx, entry_focus);
    }
}

/// The control a screen focuses when it is entered with nothing remembered, the Dioxus route's
/// `autofocus`: the first persona card, the library's first card (or its Retry), the settings
/// entry row. `None` while that control does not exist yet: the screen's first candidate stands
/// in until it lands (`focus::entry_ready`).
pub fn entry_focus(s: &State) -> Option<String> {
    match &s.screen {
        Screen::Profiles => profiles::entry_key(s),
        Screen::ProfileApps { profile_id } => apps::entry_key(s, profile_id),
        Screen::Settings => settings::entry_key(s),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use rune::{App, AppSpec, Cx, El, Env, Key, KeyEvent, Mods, el};

    use super::*;
    use crate::domain::Loadable;
    use crate::state::State;

    /// A minimal screen body: real focusable cards, so navigation can be tested without the
    /// screen agents' work. Keys are the ones the profiles/apps screens will use.
    fn test_body(s: &State, _cx: &mut Cx<State>) -> El {
        let card = |key: &'static str, label: &'static str| {
            crate::ui::Button::new(label)
                .key(key)
                .on_press(move |s: &mut State| s.focus.demo.pressed = Some(key.to_owned()))
        };
        let profile = |key: &'static str, label: &'static str, id: &'static str| {
            crate::ui::Button::new(label).key(key).on_press_tx(
                move |s: &mut State, tx: &mut rune::Tx| {
                    navigate(
                        s,
                        tx,
                        Screen::ProfileApps {
                            profile_id: id.to_owned(),
                        },
                    )
                },
            )
        };
        match &s.screen {
            Screen::Profiles => rune::row()
                .key("test/profiles")
                .w_full()
                .h_full()
                .center()
                .gap(16.0)
                .child(profile("profiles/card/alice", "Alice", "alice"))
                .child(profile("profiles/card/bob", "Bob", "bob")),
            Screen::ProfileApps { .. } => rune::row()
                .key("test/apps")
                .w_full()
                .h_full()
                .center()
                .gap(16.0)
                .child(card("apps/card/steam", "Steam")),
            _ => el(),
        }
    }

    fn test_view(s: &State, cx: &mut Cx<State>) -> El {
        crate::shell::frame(s, test_body(s, cx), cx, Vec::new())
    }

    fn new_state() -> State {
        let mut s = State::default();
        crate::fixtures::fill_profiles(&mut s);
        s
    }

    fn runtime() -> rune::Runtime<State> {
        let app = App::new(AppSpec::new(
            "shell-test",
            (1000.0, 620.0),
            new_state,
            test_view,
        ))
        .on_key_capture(crate::input::on_key_capture)
        .on_key_up_capture(crate::input::on_key_up_capture);
        let mut rt = app.headless_runtime((1000.0, 620.0), Env::default());
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut rune::Runtime<State>) {
        for _ in 0..12 {
            rt.frame(0.016);
        }
    }

    fn press(rt: &mut rune::Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt);
    }

    fn focused(rt: &rune::Runtime<State>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    fn to_apps(rt: &mut rune::Runtime<State>, profile_id: &str) {
        let profile_id = profile_id.to_string();
        rt.update(move |s, tx| {
            navigate(
                s,
                tx,
                Screen::ProfileApps {
                    profile_id: profile_id.clone(),
                },
            )
        });
        settle(rt);
    }

    #[test]
    fn escape_on_apps_returns_to_profiles_and_restores_the_card() {
        let mut rt = runtime();

        // Pointer/touch press on the profile card: the card handler navigates, exactly like
        // the real profiles screen.
        rt.click("profiles/card/bob");
        settle(&mut rt);
        assert!(
            matches!(rt.state.screen, Screen::ProfileApps { .. }),
            "the profile card opened its apps"
        );
        assert_eq!(
            focused(&rt).as_deref(),
            Some("apps/card/steam"),
            "a new screen starts on its first content control, not the header chrome"
        );

        press(&mut rt, Key::Escape);

        assert_eq!(rt.state.screen, Screen::Profiles, "Escape goes up a level");
        assert_eq!(
            focused(&rt).as_deref(),
            Some("profiles/card/bob"),
            "the profile card you came from gets focus back"
        );
    }

    #[test]
    fn escape_with_a_dialog_open_closes_only_the_dialog() {
        let mut rt = runtime();
        to_apps(&mut rt, "alice");

        rt.update(|s, tx| {
            crate::dialogs::open(
                s,
                tx,
                crate::dialogs::Dialog::app_actions("alice".to_string(), "steam".to_string()),
            )
        });
        settle(&mut rt);

        press(&mut rt, Key::Escape);

        assert!(rt.state.dialogs.open.is_none(), "the dialog closed");
        assert!(
            matches!(rt.state.screen, Screen::ProfileApps { .. }),
            "the screen underneath did not change"
        );
    }

    #[test]
    fn navigate_to_apps_runs_the_domain_entry_point() {
        let app = App::new(AppSpec::new(
            "shell-domain-test",
            (1000.0, 620.0),
            new_state,
            test_view,
        ))
        .on_key_capture(crate::input::on_key_capture);
        let handle = app.handle();
        let api = crate::api::Api::start(handle);
        let mut rt = app.headless_runtime((1000.0, 620.0), Env::default());
        settle(&mut rt);
        rt.state.api = Some(api);
        let profile_id = "alice".to_string();
        rt.update(move |s, tx| {
            navigate(
                s,
                tx,
                Screen::ProfileApps {
                    profile_id: profile_id.clone(),
                },
            )
        });

        assert!(
            matches!(rt.state.domain.apps("alice"), Some(Loadable::Loading)),
            "navigate started loading this profile's apps: {:?}",
            rt.state.domain.apps("alice")
        );
    }

    #[test]
    fn focus_grid_enter_activates_the_card_exactly_once_through_key_capture() {
        let init = || State {
            screen: Screen::FocusGrid,
            ..Default::default()
        };
        let app = App::new(AppSpec::new("shell-e2e", (1000.0, 620.0), init, view))
            .on_key_capture(crate::input::on_key_capture);
        let mut rt = app.headless_runtime((1000.0, 620.0), Env::default());
        settle(&mut rt);

        press(&mut rt, Key::Down);
        assert_eq!(
            focused(&rt).as_deref(),
            Some("grid/card-0"),
            "Down moves from the demo header into the grid"
        );

        press(&mut rt, Key::Enter);

        assert_eq!(
            rt.state.focus.demo.presses, 1,
            "Enter / gamepad A presses the focused card exactly once"
        );
        assert_eq!(
            rt.state.focus.demo.pressed.as_deref(),
            Some("grid/card-0"),
            "the card that was focused is the one activated"
        );
    }
}
