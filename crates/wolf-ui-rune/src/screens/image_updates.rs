//! The "Wolf UI" section of the settings page: update the Wolf UI container image. OWNER:
//! settings agent.
//!
//! One action row ("Update Wolf UI") with the image and tag under the title and the image's
//! state on the right; while a pull runs the row shows a spinner, the percent and a progress bar.
//! The row stays focusable during a pull (a press does nothing) so focus never drops. The data
//! is [`crate::domain::settings`]'s Wolf UI image lookup; pulls go through
//! `domain::image_pulls`. All async work lands in `s.domain`; the view never blocks or polls.

use rune::{El, Tx};

use crate::domain::settings::WolfUiImageState;
use crate::domain::{Loadable, PullOutcome};
use crate::state::State;
use crate::ui;
use crate::ui::list::{ListRow, Tone, Trailing};

/// Focus key of the "Update Wolf UI" row.
pub const UPDATE_KEY: &str = "settings/updates/update";
/// Focus key of Retry after the image lookup failed.
pub const RETRY_KEY: &str = "settings/updates/retry";

/// The section, for a window `width` wide.
pub fn section(s: &State, width: f32) -> El {
    let note = if s.domain.auto_update_enabled {
        "Automatic updates are on: Wolf UI checks for a new version each time it starts."
    } else {
        "Automatic updates are off (WOLF_UI_AUTOUPDATE)."
    };
    let row = match &s.domain.wolf_ui_image {
        Loadable::NotLoaded | Loadable::Loading => {
            ListRow::new("settings/updates/loading", "Update Wolf UI", width)
                .description("Checking the installed version…")
                .loading()
        }
        Loadable::Failed(message) => ListRow::new(RETRY_KEY, "Couldn't check for updates", width)
            .description(message.clone())
            .action_label("Retry")
            .trailing(Trailing::Status("Try again".to_string(), Tone::Normal))
            .on_press_tx(|s: &mut State, tx: &mut Tx| {
                crate::domain::load_wolf_ui_image(s);
                tx.instant();
            }),
        Loadable::Ready(image) => update_row(s, image, width),
    };
    ui::list::section(
        "settings/updates",
        "Wolf UI",
        vec![(note.to_string(), Tone::Muted)],
        vec![row],
        width,
    )
}

fn update_row(s: &State, image: &WolfUiImageState, width: f32) -> El {
    let pull = s.domain.pulls.kind(&image.source);
    let outcome = s.domain.pulls.outcome(&image.source);
    let mut row = ListRow::new(UPDATE_KEY, "Update Wolf UI", width)
        .description(format!("{} · {}", image.repository, image.version));

    row = match pull {
        Some(kind) => {
            let progress = s.domain.pulls.progress(&image.source);
            row.trailing(Trailing::Busy(format!("{progress}%")))
                .action_label(format!("{} Wolf UI", kind.progress_label()))
                .extra(ui::progress(progress, ui::ProgressTone::Warning))
        }
        None => {
            let (status, tone) = image_status(image.installed, outcome);
            let row = row.trailing(Trailing::Status(status.to_string(), tone));
            if outcome == Some(PullOutcome::Downloaded) {
                row.note(
                    "The new version starts the next time Wolf UI opens.",
                    Tone::Success,
                )
            } else {
                row
            }
        }
    };

    row.on_press_tx(|s: &mut State, tx: &mut Tx| {
        let pulling = s
            .domain
            .wolf_ui_image
            .ready()
            .is_some_and(|image| s.domain.pulls.is_pulling(&image.source));
        if pulling {
            return;
        }
        crate::domain::update_wolf_ui_image(s);
        tx.instant();
    })
}

/// What the image is doing, in words and a tone.
fn image_status(installed: bool, outcome: Option<PullOutcome>) -> (&'static str, Tone) {
    match outcome {
        Some(PullOutcome::Downloaded) => ("New version ready", Tone::Success),
        Some(PullOutcome::UpToDate) => ("Up to date", Tone::Success),
        Some(PullOutcome::Failed) => ("Update failed", Tone::Error),
        None if installed => ("Installed", Tone::Muted),
        None => ("Not installed", Tone::Warning),
    }
}

// --- Scenes ---

fn scene_on_update_row(s: &mut State) {
    crate::screens::settings::scene_page(s);
    s.domain.pulls = crate::domain::ImagePullsState::default();
    crate::screens::settings::scene_focus(s, UPDATE_KEY);
}

/// `--scene settings-update-pulling`: a Wolf UI update 63 % done, the row focused.
pub fn scene_pulling(s: &mut State) {
    scene_on_update_row(s);
    let source = crate::fixtures::WOLF_UI_IMAGE.to_string();
    s.domain
        .pulls
        .active
        .insert(source.clone(), crate::domain::PullKind::Update);
    s.domain.pulls.progress.insert(source, 63);
}

/// `--scene settings-update-downloaded`: a new image is on disk, used from the next start.
pub fn scene_downloaded(s: &mut State) {
    scene_on_update_row(s);
    s.domain.pulls.outcomes.insert(
        crate::fixtures::WOLF_UI_IMAGE.to_string(),
        PullOutcome::Downloaded,
    );
}

/// `--scene settings-update-failed`: the image lookup failed; Retry takes the row's place.
pub fn scene_lookup_failed(s: &mut State) {
    crate::screens::settings::scene_page(s);
    s.domain.wolf_ui_image.set_failed(
        "Update settings could not load Moonlight apps from Wolf. Check that Wolf is running, then try again."
            .to_string(),
    );
    crate::screens::settings::scene_focus(s, RETRY_KEY);
}

#[cfg(test)]
mod tests {
    use rune::{App, AppSpec, Env, Runtime};

    use super::*;
    use crate::domain::PullKind;
    use crate::state::Screen;

    fn fixture_state() -> State {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        // No pull in flight: the Update row must start a pull.
        s.domain.pulls = crate::domain::ImagePullsState::default();
        s.screen = Screen::Settings;
        s.settings.focus_handled();
        s
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..12 {
            rt.frame(0.016);
        }
    }

    fn element(rt: &Runtime<State>, key: &str) -> rune::ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key} missing"))
    }

    /// The app boots with the fixture page state and a real (idle) API, exactly like production.
    fn runtime_with_api() -> Runtime<State> {
        let spec = AppSpec::new(
            "settings-test",
            (1280.0, 720.0),
            fixture_state,
            crate::screens::view,
        );
        let app = App::new(spec);
        let handle = app.handle();
        app.on_ready(move |_| {
            let api = crate::api::Api::start(handle.clone());
            handle.update(move |s, _| s.api = Some(api));
        })
        .headless_runtime_with_on_ready((1280.0, 720.0), Env::new(true, 1.0))
    }

    #[test]
    fn update_row_starts_a_wolf_ui_pull() {
        let mut rt = runtime_with_api();
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.api.is_some(), "on_ready installs the API");
        // Bring the row into view the way the D-pad would (it sits below the fold at 720p).
        rt.update(|s, tx| crate::focus::focus_key(s, tx, UPDATE_KEY));
        for _ in 0..30 {
            rt.frame(0.016);
        }

        rt.click(UPDATE_KEY);
        assert_eq!(
            rt.state.domain.pulls.kind(crate::fixtures::WOLF_UI_IMAGE),
            Some(PullKind::Update),
            "pressing the row calls domain::update_wolf_ui_image -> start_image_pull"
        );
    }

    #[test]
    fn a_running_pull_shows_progress_and_keeps_the_row_focusable() {
        let mut s = fixture_state();
        let source = crate::fixtures::WOLF_UI_IMAGE.to_string();
        s.domain
            .pulls
            .active
            .insert(source.clone(), PullKind::Update);
        s.domain.pulls.progress.insert(source, 63);
        let mut rt = Runtime::new(
            s,
            crate::screens::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("63%")),
            "the busy row shows the whole percent"
        );
        assert!(
            rt.elements().iter().any(|e| e.role == "progressbar"),
            "and a progress bar"
        );
        assert!(
            element(&rt, UPDATE_KEY).focusable,
            "the row keeps focus while it works, so focus never drops"
        );

        // A press while pulling changes nothing (and never stacks a second pull).
        rt.click(UPDATE_KEY);
        settle(&mut rt);
        assert_eq!(
            rt.state.domain.pulls.kind(crate::fixtures::WOLF_UI_IMAGE),
            Some(PullKind::Update)
        );
    }

    #[test]
    fn status_words_follow_the_last_pull() {
        assert_eq!(image_status(true, None).0, "Installed");
        assert_eq!(image_status(false, None).0, "Not installed");
        assert_eq!(
            image_status(true, Some(PullOutcome::Downloaded)),
            ("New version ready", Tone::Success)
        );
        assert_eq!(
            image_status(true, Some(PullOutcome::Failed)),
            ("Update failed", Tone::Error)
        );
    }

    #[test]
    fn loading_shows_a_placeholder_and_failure_offers_retry() {
        let mut s = fixture_state();
        s.domain.wolf_ui_image.set_loading();
        let mut rt = Runtime::new(
            s,
            crate::screens::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(UPDATE_KEY)),
            "no action while the image is unknown"
        );
        assert!(!element(&rt, "settings/updates/loading").focusable);

        rt.update(|s, _| s.domain.wolf_ui_image.set_failed("Wolf is offline."));
        settle(&mut rt);
        assert!(
            element(&rt, RETRY_KEY).focusable,
            "a retry row replaces the update row"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("Wolf is offline."))
        );
    }
}
