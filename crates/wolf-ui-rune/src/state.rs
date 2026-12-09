//! The single app state. Each feature owns its own sub-state struct in its own module;
//! this file only wires them together. Add fields to YOUR sub-state, not here.

use rune::AppHandle;

use crate::api::Api;

/// Which full screen is showing. Mirrors the Dioxus app's routes.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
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
    pub settings: crate::screens::settings::SettingsState,
    pub dialogs: crate::dialogs::DialogState,
    pub toasts: crate::ui::toast::Toasts,
    pub images: crate::images::ImagesState,
    pub shell: crate::shell::ShellState,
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

/// Runs once after the first frame (skipped headless). Start network, gamepad, audio here.
pub fn start_services(handle: AppHandle<State>) {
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
