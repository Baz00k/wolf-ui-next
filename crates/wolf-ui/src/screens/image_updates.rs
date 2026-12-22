//! The "Updates" section of the settings page: update the Wolf UI container image. Shown only
//! with the admin's `update` grant ([`crate::permissions`]).
//!
//! One row whose trailing end says what pressing it does or what the last attempt found. While
//! a pull runs the row shows the percent and a progress bar and stays focusable (a press does
//! nothing), so focus never drops. Image names, tags and env flags are admin facts: they stay in
//! the README and the logs, not on the TV.

use rune::{El, Tx};

use crate::domain::settings::WolfUiImageState;
use crate::domain::{Loadable, PullOutcome};
use crate::permissions::UpdateGrant;
use crate::state::State;
use crate::ui;
use crate::ui::interactive::Confirm;
use crate::ui::list::{ListRow, Tone, Trailing};

/// Focus key of the update row.
pub const UPDATE_KEY: &str = "settings/updates/update";
/// Focus key of the row after the image lookup failed (pressing it checks again).
pub const RETRY_KEY: &str = "settings/updates/retry";

const TITLE: &str = "Wolf UI";
/// The row's action before anything was tried, and its footer hint.
pub const CHECK: &str = "Check for updates";

pub fn section(s: &State, grant: UpdateGrant, width: f32) -> El {
    let row = match &s.domain.wolf_ui_image.data {
        Loadable::NotLoaded | Loadable::Loading => {
            ListRow::new("settings/updates/loading", TITLE, width).loading()
        }
        Loadable::Failed(_) => ListRow::new(RETRY_KEY, TITLE, width)
            .note("Couldn't check for updates.", Tone::Error)
            .action_label("Try again")
            .trailing(Trailing::Action("Try again".into()))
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
            row.trailing(Trailing::Progress(kind.progress_label().into(), progress))
                .action_label(format!("{} Wolf UI", kind.progress_label()))
                // A running update has nothing to confirm.
                .confirm(Confirm::Nothing)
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
            .data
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
            Self::Unchecked => Trailing::Action(CHECK.into()),
            Self::Missing => Trailing::Action("Download".into()),
            Self::Failed => Trailing::Action("Try again".into()),
            Self::UpToDate => Trailing::Status("Up to date".into(), Tone::Success),
            Self::Ready => Trailing::Status("Update ready".into(), Tone::Success),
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

#[cfg(test)]
mod tests {
    use rune::Env;

    use super::*;
    use crate::domain::PullKind;
    use crate::state::Screen;
    use crate::test_support::{
        TV, app_runtime, element, find, fixture_state, focus_on, focused, percent_shown, settle,
        shows_text,
    };

    fn settings() -> State {
        let mut s = fixture_state();
        s.screen = Screen::Settings;
        s
    }

    #[test]
    fn update_row_starts_a_wolf_ui_pull() {
        let app = crate::app(crate::spec(TV, settings));
        let handle = app.handle();
        let (_wolf, client) = crate::mock_wolf::MockWolf::unanswered();
        let mut rt = app.headless_runtime(TV, Env::new(true, 1.0));
        rt.update(move |s, _| s.api = Some(crate::api::Api::with_client(handle, client)));
        settle(&mut rt);

        rt.click(UPDATE_KEY);
        assert_eq!(
            rt.state
                .domain
                .pulls
                .kind(crate::dev::fixtures::WOLF_UI_IMAGE),
            Some(PullKind::Update)
        );
    }

    #[test]
    fn a_running_pull_counts_up_in_place_and_keeps_the_row_focused() {
        let mut rt = app_runtime(TV, settings);
        focus_on(&mut rt, UPDATE_KEY);
        let source = crate::dev::fixtures::WOLF_UI_IMAGE;
        let place = |rt: &rune::Runtime<State>, shown: &str| {
            let row = element(rt, UPDATE_KEY).path;
            let found = rt
                .elements()
                .into_iter()
                .find(|e| e.path.starts_with(&row) && e.text.as_deref() == Some(shown))
                .unwrap_or_else(|| panic!("no {shown:?} in the row"));
            [found.rect[0], found.rect[1]]
        };
        let title = place(&rt, TITLE);
        rt.update(|s, _| {
            s.domain.pulls.start(source, PullKind::Update);
        });
        settle(&mut rt);
        assert!(rt.elements().iter().any(|e| e.role == "progressbar"));
        let label = place(&rt, "Updating");
        for (value, shown) in [(5, "5%"), (11, "11%"), (68, "68%"), (100, "100%")] {
            rt.update(move |s, _| {
                s.domain.pulls.set_progress(source, value);
            });
            settle(&mut rt);
            assert_eq!(percent_shown(&rt), shown);
            assert_eq!(place(&rt, "Updating"), label, "nothing moves at {shown}");
            assert_eq!(place(&rt, TITLE), title, "nor the title at {shown}");
        }
        assert_eq!(focused(&rt).as_deref(), Some(UPDATE_KEY));
    }

    #[test]
    fn loading_shows_a_placeholder_and_failure_offers_to_check_again() {
        let mut rt = app_runtime(TV, settings);
        rt.update(|s, _| s.domain.wolf_ui_image.data.set_loading());
        settle(&mut rt);
        assert!(find(&rt, UPDATE_KEY).is_none(), "nothing to press yet");
        assert!(!element(&rt, "settings/updates/loading").focusable);

        rt.update(|s, _| s.domain.wolf_ui_image.data.set_failed("Wolf is offline."));
        settle(&mut rt);
        assert!(element(&rt, RETRY_KEY).focusable);
        assert!(
            !shows_text(&rt, "Wolf is offline."),
            "Wolf's own message goes to the log, not the TV"
        );
    }
}
