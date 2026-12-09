//! The single app state. Each feature owns its own sub-state struct in its own module;
//! this file only wires them together. Add fields to YOUR sub-state, not here.
//!
//! The wiring that needs every layer lives here too: [`poll`] (the app's one poll hook) and
//! [`react`] (what each finished domain action means on screen), so `domain` never reaches up
//! into screens, dialogs or toasts and `ui` never reaches into a screen.

use rune::{AppHandle, Tx};

use crate::api::Api;
use crate::domain::Outcome;
use crate::ui::toast::ToastKind;

/// Which full screen is showing. Mirrors the Dioxus app's routes.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Default)]
pub enum Screen {
    #[default]
    Profiles,
    ProfileApps {
        profile_id: String,
    },
    /// Settings: this device's controller and pointer settings, interface sounds and the Wolf UI
    /// update, one scrolling page (`docs/settings-design.md`).
    Settings,
    /// Debug-only text dump of domain fixtures (`fixtures-dump` scene). OWNER: domain agent.
    FixturesDump,
    /// Icon/cover loading proof screen (`--scene images`). OWNER: images agent.
    Images,
    /// Spatial-focus proof grid (`--scene focus-grid`). Owned by the focus agent.
    FocusGrid,
    /// Design-system showcase (`crate::ui::scene`), scene-only. The `Primitives*` variants are
    /// the per-family proof stills (toasts, status alerts, skeletons, progress).
    Primitives,
    PrimitivesToasts,
    PrimitivesStatus,
    PrimitivesSkeletons,
    PrimitivesProgress,
    /// Every [`crate::ui::icon::Icon`] at 32 and 64 pt (`--scene icons`), to review the set.
    Icons,
}

#[derive(Default)]
pub struct State {
    /// `None` in headless runs and unit tests; set by `start_services` after the first frame.
    pub api: Option<Api>,
    pub screen: Screen,
    pub input: crate::input::InputState,
    pub focus: crate::focus::FocusState,
    pub audio: crate::audio::AudioState,
    pub preferences: crate::preferences::PreferencesState,
    pub domain: crate::domain::DomainState,
    pub profiles: crate::screens::profiles::ProfilesState,
    pub apps: crate::screens::apps::AppsState,
    pub dialogs: crate::dialogs::DialogState,
    pub toasts: crate::ui::toast::Toasts,
    pub images: crate::images::ImagesState,
    /// The UI scale's page zoom, as the root view last set it ([`crate::theme::apply`]).
    pub zoom: crate::theme::UiZoom,
}

/// The state `main` boots with: image decodes commit the view themselves
/// ([`crate::images::ImagesState::wake_on_load`]), so a decode that lands after the placeholder
/// was drawn still shows its image on a settled screen.
pub fn initial_state(handle: AppHandle<State>) -> State {
    let mut state = State::default();
    state.images.wake_on_load(&handle);
    state
}

/// The app's `on_ready` hook: start the services once. Rune runs `on_ready` once per native
/// window creation, so a window created again (a compositor restart, a display change) would
/// otherwise start a second Wolf API runtime, gamepad reader, key-repeat worker and audio thread.
pub fn on_ready(handle: AppHandle<State>) -> impl FnMut(&rune::WindowHandle) + 'static {
    let once = std::sync::Once::new();
    move |_| once.call_once(|| start_services(handle.clone()))
}

/// Runs once after the first frame (skipped headless). Start network, gamepad, audio here.
fn start_services(handle: AppHandle<State>) {
    crate::startup_trace::mark("app.on_ready");
    let api = Api::start(handle.clone());
    handle.update(move |s, tx| {
        tx.instant();
        // Fullscreen is requested at window creation (`App::full_screen` in main.rs: winit sends
        // xdg_toplevel.set_fullscreen before the first commit); asking again here only cost Wolf's
        // compositor an extra configure and a full repaint.
        s.api = Some(api);
        s.preferences = crate::preferences::PreferencesState::load_from_env();
        crate::domain::on_services_started(s);
        crate::startup_trace::open_profile(s, tx);
    });
    crate::input::start_gamepad(handle.clone());
    crate::audio::start(handle);
}

/// The app's one `AppSpec::poll` hook: toast expiry, then the apps screen's refresh timer.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let toasts = s.toasts.poll(clock, tx);
    let apps = crate::screens::apps::poll(s, clock, tx);
    toasts || apps
}

/// The UI's reaction to a finished domain action. Returns whether it changed what the view reads.
pub fn react(s: &mut State, tx: &mut Tx, outcome: Outcome) -> bool {
    use crate::domain::app_actions::{LobbyAction, error_message, lobby_error_message};

    match outcome {
        Outcome::AppsLoaded {
            profile_id,
            first,
            changed,
        } => crate::screens::apps::on_apps_loaded(s, tx, &profile_id, first, changed),
        Outcome::AppAction {
            profile_id,
            app_id,
            action,
            result,
        } => {
            if let Err(error) = &result {
                let message = error_message(action, error);
                s.toasts.push(tx, ToastKind::Error, message, None);
            }
            // Dioxus dismisses the action menu whatever the result.
            crate::dialogs::app_action_complete(s, tx, &profile_id, &app_id);
            true
        }
        Outcome::LobbyAction {
            lobby_id,
            action,
            result,
        } => {
            match &result {
                Ok(()) if action == LobbyAction::Stop => {
                    s.toasts
                        .push(tx, ToastKind::Success, "Lobby stopped.", None);
                }
                Ok(()) => {}
                Err(error) => {
                    let message = lobby_error_message(action, error);
                    s.toasts.push(tx, ToastKind::Error, message, None);
                }
            }
            crate::dialogs::lobby_action_complete(s, tx, &lobby_id);
            true
        }
        Outcome::Paired { request, outcome } => {
            let kind = if outcome.is_success() {
                ToastKind::Success
            } else {
                ToastKind::Error
            };
            let (title, description) = outcome.message(&request.client_ip);
            s.toasts.push(tx, kind, title, Some(description));
            crate::dialogs::pair_complete(s, tx);
            true
        }
        Outcome::DeviceSaveFailed(setting) => {
            s.toasts
                .push(tx, ToastKind::Error, setting.save_error_message(), None);
            true
        }
        Outcome::SessionStopped(result) => {
            // A failure keeps the confirmation open with its inline alert and Retry.
            crate::dialogs::end_session::stop_settled(s, result.is_ok());
            match result {
                Ok(()) => tracing::info!("stream session stopped"),
                Err(error) => {
                    tracing::warn!(%error, "failed to end session");
                    s.toasts.push(
                        tx,
                        ToastKind::Error,
                        crate::domain::session::STOP_SESSION_ERROR,
                        None,
                    );
                }
            }
            tx.instant();
            true
        }
        Outcome::PullFinished {
            kind,
            title,
            outcome,
        } => {
            use crate::domain::image_pulls::{PullKind, PullOutcome, pull_message};
            if let Some(message) = pull_message(kind, &title, outcome) {
                // Dioxus has no success tone for pulls: they report with the default (info) one.
                let toast = if outcome == PullOutcome::Failed {
                    ToastKind::Error
                } else {
                    ToastKind::Info
                };
                if kind == PullKind::StartupUpdate {
                    // `ToastOptions::default().persistent()` in Dioxus: no auto-hide.
                    s.toasts.push_with(tx, toast, message, None, None);
                } else {
                    s.toasts.push(tx, toast, message, None);
                }
            }
            true
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::app_actions::{ActionError, PendingAppAction};
    use crate::domain::{AppAction, PullKind, PullOutcome};

    #[test]
    fn a_finished_app_action_dismisses_its_dialog_like_dioxus() {
        use crate::dialogs::Dialog;

        let mut s = crate::state::State::default();
        crate::fixtures::fill(&mut s);
        s.screen = crate::state::Screen::ProfileApps {
            profile_id: crate::fixtures::ALICE_PROFILE_ID.to_owned(),
        };
        let mut tx = Tx::default();
        crate::dialogs::open(
            &mut s,
            &mut tx,
            Dialog::app_actions(
                crate::fixtures::ALICE_PROFILE_ID.to_owned(),
                "254488297".to_owned(),
            ),
        );
        s.domain.pending_app_action = Some(PendingAppAction {
            profile_id: crate::fixtures::ALICE_PROFILE_ID.to_owned(),
            app_id: "254488297".to_owned(),
            action: AppAction::Start,
        });

        s.domain.pending_app_action = None;
        react(
            &mut s,
            &mut tx,
            Outcome::AppAction {
                profile_id: crate::fixtures::ALICE_PROFILE_ID.to_owned(),
                app_id: "254488297".to_owned(),
                action: AppAction::Start,
                result: Err(ActionError::Other(
                    "Wolf did not start the game.".to_owned(),
                )),
            },
        );

        assert!(
            s.dialogs.open.is_none(),
            "a failed action still dismisses the menu"
        );
        assert!(s.domain.pending_app_action.is_none());
        assert_eq!(
            s.toasts.messages().len(),
            1,
            "the failure is reported as one toast"
        );
    }

    #[test]
    fn a_startup_update_that_found_nothing_new_stays_quiet() {
        let mut s = State::default();
        let mut tx = Tx::default();
        let finished = |outcome| Outcome::PullFinished {
            kind: PullKind::StartupUpdate,
            title: "Wolf UI image".to_owned(),
            outcome,
        };
        react(&mut s, &mut tx, finished(PullOutcome::UpToDate));
        react(&mut s, &mut tx, finished(PullOutcome::Failed));
        assert!(s.toasts.messages().is_empty());

        react(&mut s, &mut tx, finished(PullOutcome::Downloaded));
        assert_eq!(s.toasts.messages().len(), 1, "a new image is worth saying");
    }
}
