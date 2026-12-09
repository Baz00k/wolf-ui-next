//! The "Updates" section of the settings page: update the Wolf UI container image. OWNER:
//! settings agent. Shown only with the admin's `update` grant ([`crate::permissions`]).
//!
//! One row, "Wolf UI", whose trailing end says what pressing it does ("Check for updates") or
//! what the last attempt found ("Up to date", "Update ready"). While a pull runs the row shows a
//! spinner, the percent and a progress bar, and stays focusable (a press does nothing) so focus
//! never drops. Image names, tags and env flags are admin facts: they live in the README and the
//! logs, not on the TV. The data is [`crate::domain::settings`]'s Wolf UI image lookup; pulls go
//! through `domain::image_pulls`. All async work lands in `s.domain`; the view never blocks or
//! polls.

use rune::{El, Tx};

use crate::domain::settings::WolfUiImageState;
use crate::domain::{Loadable, PullOutcome};
use crate::permissions::UpdateGrant;
use crate::state::State;
use crate::ui;
use crate::ui::list::{ListRow, Tone, Trailing};

/// Focus key of the update row.
pub const UPDATE_KEY: &str = "settings/updates/update";
/// Focus key of the row after the image lookup failed (pressing it checks again).
pub const RETRY_KEY: &str = "settings/updates/retry";

const TITLE: &str = "Wolf UI";
/// The row's action before anything was tried, and its footer hint.
pub const CHECK: &str = "Check for updates";

/// The section, for a window `width` wide.
pub fn section(s: &State, grant: UpdateGrant, width: f32) -> El {
    let row = match &s.domain.wolf_ui_image {
        Loadable::NotLoaded | Loadable::Loading => {
            ListRow::new("settings/updates/loading", TITLE, width).loading()
        }
        Loadable::Failed(_) => ListRow::new(RETRY_KEY, TITLE, width)
            .note("Couldn't check for updates.", Tone::Error)
            .action_label("Try again")
            .trailing(Trailing::Action("Try again".to_string()))
            .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                crate::domain::load_wolf_ui_image(s, grant);
                tx.instant();
            }),
        Loadable::Ready(image) => update_row(s, grant, image, width),
    };
    ui::list::section("settings/updates", "Updates", vec![row], width)
}

fn update_row(s: &State, grant: UpdateGrant, image: &WolfUiImageState, width: f32) -> El {
    let row = ListRow::new(UPDATE_KEY, TITLE, width);
    let row = match s.domain.pulls.kind(&image.source) {
        Some(kind) => {
            let progress = s.domain.pulls.progress(&image.source);
            row.trailing(Trailing::Busy(format!(
                "{} {progress}%",
                kind.progress_label()
            )))
            .action_label(format!("{} Wolf UI", kind.progress_label()))
            .extra(ui::progress(progress, ui::ProgressTone::Warning))
        }
        None => {
            let state = UpdateState::of(image.installed, s.domain.pulls.outcome(&image.source));
            let mut row = row
                .trailing(state.trailing())
                .action_label(state.action_label());
            if let Some((note, tone)) = state.note() {
                row = row.note(note, tone);
            }
            row
        }
    };

    row.on_press_tx(move |s: &mut State, tx: &mut Tx| {
        let pulling = s
            .domain
            .wolf_ui_image
            .ready()
            .is_some_and(|image| s.domain.pulls.is_pulling(&image.source));
        if pulling {
            return;
        }
        crate::domain::update_wolf_ui_image(s, grant);
        tx.instant();
    })
}

/// The update row when no pull is running.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum UpdateState {
    /// Nothing tried yet this run.
    Unchecked,
    /// The configured image isn't on the server (a new tag); pressing downloads it.
    Missing,
    UpToDate,
    /// A newer image is on disk; Wolf starts it for the next session.
    Ready,
    Failed,
}

impl UpdateState {
    fn of(installed: bool, outcome: Option<PullOutcome>) -> Self {
        match outcome {
            Some(PullOutcome::Downloaded) => Self::Ready,
            Some(PullOutcome::UpToDate) => Self::UpToDate,
            Some(PullOutcome::Failed) => Self::Failed,
            None if installed => Self::Unchecked,
            None => Self::Missing,
        }
    }

    /// A button-like label when pressing is the point, a status when the answer is.
    fn trailing(self) -> Trailing {
        match self {
            Self::Unchecked => Trailing::Action(CHECK.to_string()),
            Self::Missing => Trailing::Action("Download".to_string()),
            Self::Failed => Trailing::Action("Try again".to_string()),
            Self::UpToDate => Trailing::Status("Up to date".to_string(), Tone::Success),
            Self::Ready => Trailing::Status("Update ready".to_string(), Tone::Success),
        }
    }

    /// What A does, also the footer's Confirm hint.
    fn action_label(self) -> &'static str {
        match self {
            Self::Unchecked => CHECK,
            Self::Missing => "Download Wolf UI",
            Self::Failed => "Try again",
            Self::UpToDate | Self::Ready => "Check again",
        }
    }

    fn note(self) -> Option<(&'static str, Tone)> {
        match self {
            Self::Ready => Some(("Starts the next time you connect.", Tone::Muted)),
            Self::Failed => Some(("Couldn't download the update.", Tone::Error)),
            Self::Unchecked | Self::Missing | Self::UpToDate => None,
        }
    }
}

// --- Scenes ---

fn scene_on_update_row(s: &mut State, outcome: Option<PullOutcome>) {
    crate::screens::settings::scene_page(s);
    s.domain.pulls = crate::domain::ImagePullsState::default();
    if let Some(outcome) = outcome {
        s.domain
            .pulls
            .outcomes
            .insert(crate::fixtures::WOLF_UI_IMAGE.to_string(), outcome);
    }
    crate::screens::settings::scene_focus(s, UPDATE_KEY);
}

/// `--scene settings-update`: nothing tried yet; the row offers "Check for updates".
pub fn scene_unchecked(s: &mut State) {
    scene_on_update_row(s, None);
}

/// `--scene settings-update-pulling`: a Wolf UI update 63 % done, the row focused.
pub fn scene_pulling(s: &mut State) {
    scene_on_update_row(s, None);
    let source = crate::fixtures::WOLF_UI_IMAGE.to_string();
    s.domain
        .pulls
        .active
        .insert(source.clone(), crate::domain::PullKind::Update);
    s.domain.pulls.progress.insert(source, 63);
}

/// `--scene settings-update-current`: the check found nothing newer.
pub fn scene_up_to_date(s: &mut State) {
    scene_on_update_row(s, Some(PullOutcome::UpToDate));
}

/// `--scene settings-update-downloaded`: a new image is on disk, used from the next session.
pub fn scene_downloaded(s: &mut State) {
    scene_on_update_row(s, Some(PullOutcome::Downloaded));
}

/// `--scene settings-update-pull-failed`: the download failed; the row offers to try again.
pub fn scene_pull_failed(s: &mut State) {
    scene_on_update_row(s, Some(PullOutcome::Failed));
}

/// `--scene settings-update-failed`: the image lookup failed; the row checks again.
pub fn scene_lookup_failed(s: &mut State) {
    crate::screens::settings::scene_page(s);
    s.domain
        .wolf_ui_image
        .set_failed("Wolf returned no Moonlight apps.");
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
                .any(|e| e.text.as_deref() == Some("Updating 63%")),
            "the busy row says what it is doing and how far it got"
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

    fn texts(rt: &Runtime<State>) -> Vec<String> {
        rt.elements().into_iter().filter_map(|e| e.text).collect()
    }

    #[test]
    fn the_row_says_what_pressing_it_does_and_what_the_last_check_found() {
        let cases = [
            (None, true, "Check for updates", "Check for updates"),
            (None, false, "Download", "Download Wolf UI"),
            (
                Some(PullOutcome::UpToDate),
                true,
                "Up to date",
                "Check again",
            ),
            (
                Some(PullOutcome::Downloaded),
                true,
                "Update ready",
                "Check again",
            ),
            (Some(PullOutcome::Failed), true, "Try again", "Try again"),
        ];
        for (outcome, installed, shown, action) in cases {
            let mut s = fixture_state();
            if let Some(image) = s.domain.wolf_ui_image.ready_mut() {
                image.installed = installed;
            }
            if let Some(outcome) = outcome {
                s.domain
                    .pulls
                    .outcomes
                    .insert(crate::fixtures::WOLF_UI_IMAGE.to_string(), outcome);
            }
            let mut rt = Runtime::new(
                s,
                crate::screens::view,
                (1920.0, 1080.0),
                Env::new(true, 1.0),
            );
            settle(&mut rt);
            assert!(
                texts(&rt).iter().any(|t| t == shown),
                "{outcome:?}: shows {shown:?}"
            );
            let row = element(&rt, UPDATE_KEY);
            assert!(row.focusable, "{outcome:?}: the row is always pressable");
            assert_eq!(row.label.as_deref(), Some(action), "{outcome:?}");
        }
    }

    #[test]
    fn the_unchecked_row_draws_its_action_like_a_button() {
        let mut rt = Runtime::new(
            fixture_state(),
            crate::screens::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);
        let row = element(&rt, UPDATE_KEY);
        let chip = rt
            .elements()
            .into_iter()
            .find(|e| e.text.as_deref() == Some(CHECK))
            .expect("the action label is drawn");
        assert!(
            chip.rect[0] > row.rect[0] + row.rect[2] / 2.0,
            "it sits at the row's trailing end: {:?} in {:?}",
            chip.rect,
            row.rect
        );
        for admin in ["wolf-ui-next", "WOLF_UI_AUTOUPDATE", "Installed"] {
            assert!(
                !texts(&rt).iter().any(|t| t.contains(admin)),
                "no admin detail on the page: {admin}"
            );
        }
    }

    #[test]
    fn loading_shows_a_placeholder_and_failure_offers_to_check_again() {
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
        let retry = element(&rt, RETRY_KEY);
        assert!(retry.focusable, "a retry row replaces the update row");
        assert_eq!(retry.label.as_deref(), Some("Try again"));
        let texts = texts(&rt);
        assert!(texts.iter().any(|t| t == "Couldn't check for updates."));
        assert!(
            !texts.iter().any(|t| t == "Wolf is offline."),
            "Wolf's own message goes to the log, not the TV"
        );
    }
}
