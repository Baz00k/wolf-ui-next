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
const BROKEN_PULL: &str = "1001756093";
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

/// The co-op branch: the "Protect lobby?" question.
pub fn app_protect(s: &mut State) {
    apps_base(s, fixtures::ALICE_PROFILE_ID);
    open(
        s,
        Dialog::AppActions {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
            app_id: ALICE_STEAM.to_string(),
        },
    );
    s.dialogs.step = DialogStep::ProtectCoop;
    s.dialogs.focus_pending = Some("dialog/protect/no".to_string());
    rune::scene_focus("dialog/protect/no", true);
}

/// The co-op branch: "Choose lobby PIN" with two digits entered.
pub fn app_coop_pin(s: &mut State) {
    apps_base(s, fixtures::ALICE_PROFILE_ID);
    open(
        s,
        Dialog::AppActions {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
            app_id: ALICE_STEAM.to_string(),
        },
    );
    s.dialogs.step = DialogStep::Pin(PinStep::Coop);
    s.dialogs.pin = vec![1, 2];
    s.dialogs.focus_pending = Some(pin::digit_key(3));
    rune::scene_focus(pin::digit_key(3), true);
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

/// The not-installed case: only Download is offered.
pub fn app_missing(s: &mut State) {
    apps_base(s, fixtures::ALICE_PROFILE_ID);
    open(
        s,
        Dialog::AppActions {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
            app_id: BROKEN_PULL.to_string(),
        },
    );
    rune::scene_focus("dialog/app/download", true);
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

/// A lobby action in flight: Join's row spins and every row is disabled.
pub fn lobby_busy(s: &mut State) {
    profiles_base(s);
    open(
        s,
        Dialog::LobbyActions {
            lobby_id: COOP_LOBBY.to_string(),
        },
    );
    s.domain.pending_lobby_action = Some(crate::domain::PendingLobbyAction {
        lobby_id: COOP_LOBBY.to_string(),
        action: LobbyAction::Join,
    });
    s.dialogs.focus_pending = Some("dialog/lobby/stop".to_string());
    rune::scene_focus("dialog/lobby/stop", true);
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

/// The profile PIN gate after a wrong PIN: Dioxus closes the prompt and shows an error toast.
/// There is no inline error state to draw (`profiles_grid.rs`), so this is the real result.
pub fn profile_pin_wrong(s: &mut State) {
    profiles_base(s);
    s.toasts.push(
        &mut rune::Tx::default(),
        crate::ui::toast::ToastKind::Error,
        crate::domain::app_actions::INCORRECT_PIN_MESSAGE,
        None,
    );
    s.focus.seed("profiles/card/bob");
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
