//! Apps library scenes (`apps*`): the stress profile's 12 apps plus every load state, a seeded
//! scrolled grid, the cover path with real fixture icons and the late-load sort cases.

use crate::dev::fixtures;
use crate::domain::Loadable;
use crate::domain::apps::{AppFilter, AppsData};
use crate::screens::apps::{card_key, cards_for};
use crate::state::{Screen, State};

fn common(s: &mut State, profile_id: &str) {
    fixtures::fill(s);
    s.screen = Screen::ProfileApps {
        profile_id: profile_id.to_owned(),
    };
    s.images.fixtures = true;
}

/// 12 apps, one playing (Arcade 02), one missing image (Arcade 09), no pull in flight.
pub fn stress(s: &mut State) {
    common(s, fixtures::STRESS_PROFILE_ID);
    s.domain.pulls = crate::domain::ImagePullsState::default();
    decorate_covers(s, fixtures::STRESS_PROFILE_ID);
}

/// Proof that the cover path decodes real Wolf icons: Alice's 3 apps (remote cover + icon).
pub fn covers(s: &mut State) {
    common(s, fixtures::ALICE_PROFILE_ID);
    s.domain.pulls = crate::domain::ImagePullsState::default();
}

pub fn loading(s: &mut State) {
    common(s, fixtures::STRESS_PROFILE_ID);
    s.domain.profile_apps.insert(
        fixtures::STRESS_PROFILE_ID.to_owned(),
        Loadable::Loading.into(),
    );
}

pub fn error(s: &mut State) {
    common(s, fixtures::STRESS_PROFILE_ID);
    s.domain.profile_apps.insert(
        fixtures::STRESS_PROFILE_ID.to_owned(),
        Loadable::Failed(crate::domain::apps::APPS_LOAD_ERROR.to_owned()).into(),
    );
}

pub fn empty(s: &mut State) {
    common(s, fixtures::EMPTY_PROFILE_ID);
    s.domain.profile_apps.insert(
        fixtures::EMPTY_PROFILE_ID.to_owned(),
        Loadable::Ready(fixtures::apps_data(fixtures::EMPTY_PROFILE_ID)).into(),
    );
}

/// A Docker image pull at 42 %: Arcade 08 uses the Steam image, so its card shows the badge and
/// the per-card progress bar. Focus is seeded on it so the snapshot proves the scrolled card.
pub fn pulling(s: &mut State) {
    common(s, fixtures::STRESS_PROFILE_ID);
    decorate_covers(s, fixtures::STRESS_PROFILE_ID);
    fixtures::fill_pull(s);
    let profile_id = fixtures::STRESS_PROFILE_ID;
    let pulling = s.domain.apps_ready(profile_id).and_then(|data| {
        let cards = cards_for(s, profile_id, data);
        cards
            .iter()
            .find(|card| {
                crate::domain::apps::docker_image(&card.source)
                    .is_some_and(|image| s.domain.pulls.is_pulling(image))
            })
            .map(card_key)
    });
    if let Some(key) = pulling {
        s.focus.seed(key);
    }
}

/// Focus seeded on the last card so focus reveal has scrolled the grid, as a D-pad would.
pub fn scrolled(s: &mut State) {
    stress(s);
    let profile_id = fixtures::STRESS_PROFILE_ID;
    let last = s
        .domain
        .apps_ready(profile_id)
        .and_then(|data| cards_for(s, profile_id, data).last().cloned())
        .map(|card| card_key(&card));
    if let Some(key) = last {
        s.focus.seed(key);
    }
}

/// Proof scene for the late library: the screen boots the loading skeleton, and eight apps arrive
/// on the next frame with their order reversed, so the alphabetical first card is the last one of
/// the availability order. The grid keeps the skeleton's box (same rows), so its layout callback
/// never fires and the focus snapshot keeps the skeleton's targets: the state where a hover or an
/// arrow can miss.
pub fn sort_scroll(s: &mut State) {
    common(s, fixtures::STRESS_PROFILE_ID);
    s.domain.pulls = crate::domain::ImagePullsState::default();
    let mut data = fixtures::apps_data(fixtures::STRESS_PROFILE_ID);
    data.apps.truncate(8);
    data.apps.reverse();
    decorate_icons(&mut data);
    s.domain.profile_apps.insert(
        fixtures::STRESS_PROFILE_ID.to_owned(),
        Loadable::Loading.into(),
    );
    s.dev.late_apps = Some(data);
}

/// `apps-sort-scroll` starting sorted A-Z, so the footer Sort action (Menu, then Confirm on
/// Available) re-sorts while a card is focused. The same stale-snapshot state as `sort_scroll`.
pub fn sort_action(s: &mut State) {
    sort_scroll(s);
    s.apps.filter = AppFilter::Alphabetical;
}

/// The stress profile's synthetic process apps have no icon paths. Give them the dev Wolf's
/// checked-in fixture icons so the proof snapshot exercises the real `images::cover` path (data is
/// otherwise untouched).
fn decorate_covers(s: &mut State, profile_id: &str) {
    let Some(data) = s
        .domain
        .profile_apps
        .get_mut(profile_id)
        .and_then(|remote| remote.data.ready_mut())
    else {
        return;
    };
    decorate_icons(data);
}

/// The checked-in fixture icons, cycled across the stress apps (which have no icon paths).
fn decorate_icons(data: &mut AppsData) {
    const ICONS: [&str; 4] = [
        "icons/blue.png",
        "icons/green.png",
        "icons/orange.png",
        "icons/purple.png",
    ];
    for (index, app) in data.apps.iter_mut().enumerate() {
        if app.icon_png_path.as_deref().is_none_or(str::is_empty) {
            app.icon_png_path = Some(ICONS[index % ICONS.len()].to_owned());
        }
    }
}
