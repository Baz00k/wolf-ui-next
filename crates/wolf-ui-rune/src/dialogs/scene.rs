//! Proof scenes for the dialogs (`--scene dialog-*`).
//!
//! Every scene is the real route the dialog opens over — the apps grid for app actions, the
//! profiles screen for the lobby and profile PIN gates — with fixtures loaded and the modal
//! opened exactly as a press would open it. `screens::view` draws `dialogs::view` above every
//! route, so these are the same pixels the user gets, with no scene-only screen variant.

use crate::domain::LobbyAction;
use crate::fixtures;
use crate::state::{Screen, State};

use super::{Dialog, DialogStep, PinStep, pin};

const ALICE_STEAM: &str = "254488297";
const ARCADE_02: &str = "2038674283";
const COOP_LOBBY: &str = "fixture-lobby-coop";

/// Empty, running and busy app action dialogs over Alice's app grid.
pub fn app(s: &mut State) {
    apps_base(s, fixtures::ALICE_PROFILE_ID);
    open(
        s,
        Dialog::AppActions {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
            app_id: ALICE_STEAM.to_string(),
        },
    );
    rune::scene_focus("dialog/app/start", true);
}

pub fn app_playing(s: &mut State) {
    apps_base(s, fixtures::STRESS_PROFILE_ID);
    open(
        s,
        Dialog::AppActions {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
            app_id: ARCADE_02.to_string(),
        },
    );
    rune::scene_focus("dialog/app/connect", true);
}

pub fn app_busy(s: &mut State) {
    apps_base(s, fixtures::ALICE_PROFILE_ID);
    let profile_id = fixtures::ALICE_PROFILE_ID.to_string();
    s.domain.pending_app_action = Some(crate::domain::PendingAppAction {
        profile_id: profile_id.clone(),
        app_id: ALICE_STEAM.to_string(),
        action: crate::domain::AppAction::Start,
    });
    open(
        s,
        Dialog::AppActions {
            profile_id,
            app_id: ALICE_STEAM.to_string(),
        },
    );
    rune::scene_focus("dialog/app/coop", true);
}

/// The lobby action menu (Join / Stop) over the profiles screen.
pub fn lobby(s: &mut State) {
    profiles_base(s);
    open(
        s,
        Dialog::LobbyActions {
            lobby_id: COOP_LOBBY.to_string(),
        },
    );
    rune::scene_focus("dialog/lobby/join", true);
}

/// A PIN-protected lobby in its join-PIN step with two digits entered.
pub fn lobby_pin(s: &mut State) {
    profiles_base(s);
    open(
        s,
        Dialog::LobbyActions {
            lobby_id: COOP_LOBBY.to_string(),
        },
    );
    s.dialogs.step = DialogStep::Pin(PinStep::Lobby(LobbyAction::Join));
    s.dialogs.pin = vec![1, 2];
    // The dialog's first layout focuses this control (a scene names the one it wants in proof).
    s.dialogs.focus_pending = Some(pin::digit_key(3));
    rune::scene_focus(pin::digit_key(3), true);
}

/// The profile PIN gate over the profiles screen with two digits entered.
pub fn profile_pin(s: &mut State) {
    profiles_base(s);
    open(
        s,
        Dialog::ProfilePin {
            profile_id: fixtures::PIN_PROFILE_ID.to_string(),
        },
    );
    s.dialogs.pin = vec![1, 2];
    s.dialogs.focus_pending = Some(pin::digit_key(3));
    rune::scene_focus(pin::digit_key(3), true);
}

/// The profile PIN gate after a wrong PIN: inline feedback, cleared dots.
pub fn profile_pin_wrong(s: &mut State) {
    profiles_base(s);
    open(
        s,
        Dialog::ProfilePin {
            profile_id: fixtures::PIN_PROFILE_ID.to_string(),
        },
    );
    s.dialogs.pin.clear();
    s.dialogs.error = Some(crate::domain::app_actions::INCORRECT_PIN_MESSAGE.to_string());
    s.dialogs.focus_pending = Some(pin::digit_key(1));
    rune::scene_focus(pin::digit_key(1), true);
}

fn profiles_base(s: &mut State) {
    fixtures::fill(s);
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    // The scene names the exact control to focus; the shell's first-layout boot would otherwise
    // resolve the screen's first candidate (the modal's close button) and win.
    s.shell.focus_pending = false;
}

fn apps_base(s: &mut State, profile_id: &str) {
    fixtures::fill(s);
    s.images.fixtures = true;
    // The app dialog scenes show a clean "check for update" row; drop the fixture pull so it is
    // not rendered as in-flight.
    s.domain.pulls = Default::default();
    s.screen = Screen::ProfileApps {
        profile_id: profile_id.to_string(),
    };
    s.shell.focus_pending = false;
}

fn open(s: &mut State, dialog: Dialog) {
    super::open(s, &mut rune::Tx::default(), dialog);
}
