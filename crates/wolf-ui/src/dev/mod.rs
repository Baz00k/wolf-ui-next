//! Development-only code: the headless scenes (`--scene <name>`), the fixture data they and the
//! tests load, and the showcase screens that exist only for snapshots. Compiled for tests and for
//! `--features dev-scenes` (`mise run scene`); the release image never contains it.

pub mod fixtures;
mod fixtures_dump;
pub mod focus_grid;
mod images;
mod primitives;
pub mod scenes;

use rune::{Cx, El, Tx, el};

use crate::domain::Loadable;
use crate::domain::apps::AppsData;
use crate::state::{Screen, State};

pub use scenes::SCENES;

/// A showcase screen, drawn instead of the routed screens: its own full-window layout, no app
/// frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DevScreen {
    /// Text dump of the fixture domain data (`fixtures-dump`).
    FixturesDump,
    /// Icon and cover loading proof (`images`).
    Images,
    /// Spatial-focus proof grid (`focus-grid*`).
    FocusGrid,
    /// Design-system showcase (`primitives*`) and its per-family stills.
    Primitives,
    PrimitivesToasts,
    PrimitivesStatus,
    PrimitivesSkeletons,
    PrimitivesProgress,
    /// Every [`crate::ui::icon::Icon`] at 32 and 64 pt (`icons`).
    Icons,
}

/// Scene-only state (`State::dev`).
#[derive(Default)]
pub struct DevState {
    /// The showcase drawn instead of `State::screen`, if any.
    pub screen: Option<DevScreen>,
    pub focus_grid: focus_grid::FocusGridState,
    /// `apps-sort-scroll`: a library that arrives one frame after the skeleton has laid out,
    /// like the real `/apps` response ([`poll`]).
    pub late_apps: Option<AppsData>,
}

/// Draw `screen` instead of the routed screens.
fn show(s: &mut State, screen: DevScreen) {
    s.dev.screen = Some(screen);
}

/// The showcase in place of the app frame (`screens::view`), with the open dialog above it.
pub fn framed(screen: DevScreen, s: &State, cx: &mut Cx<State>) -> El {
    let body = match screen {
        DevScreen::FixturesDump => fixtures_dump::view(s, cx),
        DevScreen::Images => images::view(s),
        DevScreen::FocusGrid => focus_grid::view(s),
        DevScreen::Primitives => primitives::view(s, cx),
        DevScreen::PrimitivesToasts => primitives::view_toasts(s, cx),
        DevScreen::PrimitivesStatus => primitives::view_status(s, cx),
        DevScreen::PrimitivesSkeletons => primitives::view_skeletons(s, cx),
        DevScreen::PrimitivesProgress => primitives::view_progress(s, cx),
        DevScreen::Icons => primitives::view_icons(s, cx),
    };
    let overlays = crate::dialogs::view(s);
    s.focus.committing();
    el().key("shell/root")
        .w_full()
        .h_full()
        .fill(crate::theme::palette().background)
        .child(body)
        .children(overlays)
}

/// Whether a showcase's own modal owns input (the `focus-grid-modal` dialog).
pub fn modal_open(s: &State) -> bool {
    s.dev.focus_grid.dialog
}

/// The app's poll hook in a dev build: delivers `apps-sort-scroll`'s late library, then
/// [`crate::state::poll`].
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    if let Screen::ProfileApps { profile_id } = &s.screen
        && crate::focus::entry_settled(s)
        && let Some(data) = s.dev.late_apps.take()
    {
        let profile_id = profile_id.clone();
        s.domain
            .profile_apps
            .insert(profile_id.clone(), Loadable::Ready(data).into());
        crate::screens::apps::focus_after_load(s, tx, &profile_id);
        return true;
    }
    crate::state::poll(s, clock, tx)
}
