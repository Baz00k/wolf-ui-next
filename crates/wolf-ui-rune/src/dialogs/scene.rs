//! Proof scenes for the dialogs (`--scene dialog-*`) and the lightweight backdrops they sit over.
//!
//! These scenes route through `Screen::Dialogs` (a scene-only variant added for wave 2) so the
//! modal is drawn over a plausible screen while the shell agent is still wiring
//! `dialogs::view` above every route. When the shell merges, the variant and its match arm can
//! be dropped; the six scene rows stay.

use rune::{Cx, El, TextStyle, col, row, text};

use crate::domain::LobbyAction;
use crate::domain::apps::{AppFilter, app_cards};
use crate::fixtures;
use crate::images;
use crate::state::{Screen, State};
use crate::theme::{palette, space};
use crate::ui::{BadgeVariant, badge};

use super::{Dialog, DialogStep, PinStep, pin};

const ALICE_STEAM: &str = "254488297";
const ARCADE_02: &str = "2038674283";
const COOP_LOBBY: &str = "fixture-lobby-coop";

/// Empty, running and busy app action dialogs.
pub fn app(s: &mut State) {
    base(s);
    open(
        s,
        Dialog::AppActions {
            profile_id: fixtures::ALICE_PROFILE_ID.to_string(),
            app_id: ALICE_STEAM.to_string(),
        },
    );
}

pub fn app_playing(s: &mut State) {
    base(s);
    open(
        s,
        Dialog::AppActions {
            profile_id: fixtures::STRESS_PROFILE_ID.to_string(),
            app_id: ARCADE_02.to_string(),
        },
    );
}

pub fn app_busy(s: &mut State) {
    base(s);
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
}

/// The lobby action menu (Join / Stop) before any PIN prompt.
pub fn lobby(s: &mut State) {
    base(s);
    open(
        s,
        Dialog::LobbyActions {
            lobby_id: COOP_LOBBY.to_string(),
        },
    );
}

/// A PIN-protected lobby in its join-PIN step with two digits entered.
pub fn lobby_pin(s: &mut State) {
    base(s);
    open(
        s,
        Dialog::LobbyActions {
            lobby_id: COOP_LOBBY.to_string(),
        },
    );
    s.dialogs.step = DialogStep::Pin(PinStep::Lobby(LobbyAction::Join));
    s.dialogs.pin = vec![1, 2];
    s.dialogs.focus_pending = None;
    rune::scene_focus(pin::digit_key(3), true);
}

/// The profile PIN gate with two digits entered.
pub fn profile_pin(s: &mut State) {
    base(s);
    open(
        s,
        Dialog::ProfilePin {
            profile_id: fixtures::PIN_PROFILE_ID.to_string(),
        },
    );
    s.dialogs.pin = vec![1, 2];
    s.dialogs.focus_pending = None;
    rune::scene_focus(pin::digit_key(3), true);
}

/// The profile PIN gate after a wrong PIN: inline feedback, cleared dots.
pub fn profile_pin_wrong(s: &mut State) {
    base(s);
    open(
        s,
        Dialog::ProfilePin {
            profile_id: fixtures::PIN_PROFILE_ID.to_string(),
        },
    );
    s.dialogs.pin.clear();
    s.dialogs.error = Some(crate::domain::app_actions::INCORRECT_PIN_MESSAGE.to_string());
    s.dialogs.focus_pending = None;
    rune::scene_focus(pin::digit_key(1), true);
}

fn base(s: &mut State) {
    s.screen = Screen::Dialogs;
    fixtures::fill(s);
    s.images.fixtures = true;
    // The app dialog scenes show a clean "check for update" row; drop the fixture pull so it is
    // not rendered as in-flight.
    s.domain.pulls = Default::default();
}

fn open(s: &mut State, dialog: Dialog) {
    super::open(s, &mut rune::Tx::default(), dialog);
}

/// The scene root: a representative screen behind the modal.
pub fn scene_view(s: &State, cx: &mut Cx<State>) -> El {
    let backdrop = match s.dialogs.open.as_ref() {
        Some(Dialog::AppActions { profile_id, .. }) => apps_backdrop(s, cx, profile_id),
        _ => profiles_backdrop(s, cx),
    };
    let mut root = col()
        .key("dialog-proof-root")
        .w_full()
        .h_full()
        .fill(palette().background)
        .child(backdrop);
    if let Some(overlay) = super::view(s, cx) {
        root = root.child(overlay);
    }
    root
}

fn apps_backdrop(s: &State, cx: &mut Cx<State>, profile_id: &str) -> El {
    let c = palette();
    let name = s
        .domain
        .profiles_ready()
        .and_then(|data| data.find(profile_id))
        .map(|profile| profile.name.clone())
        .unwrap_or_else(|| "Library".to_string());
    let cards = s
        .domain
        .apps_ready(profile_id)
        .map(|data| app_cards(data, profile_id, AppFilter::Alphabetical))
        .unwrap_or_default();

    let mut grid = row()
        .key("bg-app-grid")
        .w_full()
        .gap(space::S6)
        .items_start();
    for card in cards.iter().take(5) {
        let path = card
            .cover_src
            .as_deref()
            .or(card.source.icon_png_path.as_deref());
        grid = grid.child(
            col()
                .key(format!("bg-app/{}", card.id))
                .w(176.0)
                .gap(space::S3)
                .child(images::cover(s, cx, path, (176.0, 235.0), &card.title))
                .child(
                    text(card.title.clone())
                        .key("title")
                        .font(TextStyle::new(18.0, 600.0))
                        .color(c.foreground)
                        .truncate(),
                ),
        );
    }

    col()
        .key("bg-apps")
        .w_full()
        .h_full()
        .fill(c.background)
        .px(space::S12)
        .py(space::S10)
        .gap(space::S8)
        .child(
            row()
                .key("bg-apps-header")
                .w_full()
                .items_end()
                .gap(space::S4)
                .child(
                    text(format!("{name}'s apps"))
                        .key("title")
                        .font(TextStyle::new(40.0, 700.0))
                        .color(c.foreground),
                ),
        )
        .child(grid)
}

fn profiles_backdrop(s: &State, cx: &mut Cx<State>) -> El {
    let c = palette();
    let mut profiles = row()
        .key("bg-profile-row")
        .w_full()
        .gap(space::S8)
        .items_start();
    if let Some(data) = s.domain.profiles_ready() {
        for profile in data.profiles() {
            let path = profile.icon_png_path.trim();
            profiles = profiles.child(
                col()
                    .key(format!("bg-profile/{}", profile.id))
                    .w(images::AVATAR)
                    .items_center()
                    .gap(space::S3)
                    .child(images::avatar(
                        s,
                        cx,
                        (!path.is_empty()).then_some(path),
                        images::AVATAR,
                        &profile.name,
                    ))
                    .child(
                        text(profile.name.clone())
                            .key("name")
                            .font(TextStyle::new(22.0, 600.0))
                            .color(c.foreground),
                    ),
            );
        }
    }

    let mut lobby_card = col()
        .key("bg-lobby")
        .w(images::AVATAR)
        .items_center()
        .gap(space::S3)
        .child(
            rune::el()
                .key("tile")
                .size(images::AVATAR, images::AVATAR)
                .radius(images::AVATAR * 0.5)
                .fill(c.card)
                .border(2.0, c.border)
                .center()
                .child(
                    text(if let Some(lobby) = s.domain.lobbies.first() {
                        format!("{}", lobby.connected_sessions.len())
                    } else {
                        "0".to_string()
                    })
                    .font(TextStyle::new(44.0, 700.0))
                    .color(c.foreground),
                ),
        )
        .child(
            text(
                s.domain
                    .lobbies
                    .first()
                    .map(|lobby| lobby.name.clone())
                    .unwrap_or_else(|| "Lobby".to_string()),
            )
            .key("name")
            .font(TextStyle::new(22.0, 600.0))
            .color(c.foreground),
        );
    if s.domain
        .lobbies
        .first()
        .is_some_and(|lobby| lobby.pin_required)
    {
        lobby_card = lobby_card.child(badge(BadgeVariant::Warning, "PIN"));
    }

    col()
        .key("bg-profiles")
        .w_full()
        .h_full()
        .fill(c.background)
        .px(space::S12)
        .py(space::S10)
        .gap(space::S12)
        .child(
            text("Who's playing?")
                .key("bg-profiles-title")
                .font(TextStyle::new(48.0, 700.0))
                .color(c.foreground),
        )
        .child(profiles.child(lobby_card))
}
