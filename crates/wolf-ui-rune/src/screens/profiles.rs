//! Profiles screen body: pick who's playing, plus the live multi-user lobby list.
//!
//! Port of `crates/wolf-ui/src/views/profiles/index.rs`,
//! `components/profiles_grid.rs` and `components/persona_card.rs` (body only: the app shell
//! draws the page header, footer and back chrome around this view).
//!
//! States, all from one [`Loadable`]:
//! - loading / not loaded → three persona-card skeletons (the Dioxus `ProfilesLoading`),
//! - load failed → error alert with Retry (`crate::domain::load_profiles`),
//! - ready but `success == false` → error alert, same wording as Dioxus,
//! - ready and empty → info alert telling the admin to create a profile,
//! - ready → the persona grid: every profile card (avatar + name, PIN badge when protected)
//!   followed by every multi-user lobby card (group glyph, connected-player badge, PIN badge).
//!
//! Pressing a profile opens its PIN dialog or enters its apps; pressing a lobby opens the lobby
//! actions dialog. Focus is the shared geometric system: every card is one stable keyed
//! focusable (`profiles/card/<id>`, `profiles/lobby/<id>`), so D-pad/arrows/pointer all work with
//! no navigation code here. The first profile is focused on first show.
//!
//! Scenes prove every state; see `crate::scenes` for the `profiles*` rows.

use rune::{Cx, El, ScrollSpec, Shape, TextStyle, Tx, col, el, row, text};
use wolf_api::lobbies::Lobby;
use wolf_api::types::Profile;

use crate::dialogs::Dialog;
use crate::domain::Loadable;
use crate::domain::profiles::{PROFILES_LOAD_ERROR, ProfilesData};
use crate::state::{Screen, State};
use crate::theme::{palette, radius, space};
use crate::ui::{
    BadgeVariant, Button, ButtonSize, ButtonVariant, StatusAlertVariant, badge, card_trigger_tx,
    skeleton, status_alert,
};

/// Per-screen state owned by this view.
#[derive(Default)]
pub struct ProfilesState {
    /// Height of the scroll viewport, measured on layout. The grid wrapper uses it as a minimum
    /// so a short list is centered vertically (`min-h-full` in Dioxus) while a long list still
    /// scrolls. `0.0` until the first layout.
    pub body_height: f32,
}

/// The Dioxus grid asks for at most five columns; `theme::card_width` fits fewer on narrow
/// windows, exactly like Tailwind's `auto-fit, minmax(18rem, 22rem)`.
const COLUMNS: usize = 5;
/// Dioxus `CARD_SKELETON_COUNT`.
const SKELETON_COUNT: usize = 3;

/// Focus key of the error-state retry button. Boot also uses it to notice that the retry
/// succeeded and focus should move from the (now gone) button onto the first persona card.
const RETRY_KEY: &str = "profiles/retry";

/// `text-4xl font-bold tracking-tight`: names are read from a couch.
const NAME: TextStyle = TextStyle::new(36.0, 700.0).lh(40.0).tracking(-0.9);

fn profile_key(id: &str) -> String {
    format!("profiles/card/{id}")
}

fn lobby_key(id: &str) -> String {
    format!("profiles/lobby/{id}")
}

// ---------------------------------------------------------------------------
// View
// ---------------------------------------------------------------------------

pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    // Until the first layout reports the real body height, assume the screen is the body (no
    // shell chrome): close enough that a centered short list does not visibly jump.
    let min_height = if s.profiles.body_height > 0.0 {
        s.profiles.body_height
    } else {
        cx.window_size().1
    };
    // Dioxus's section padding (`px-6 sm:px-16`) and a few points of scrollbar safety so an
    // exactly-fitting row never wraps a column at a fractional width.
    let window_width = cx.window_size().0;
    let page_pad = if window_width >= 1280.0 {
        space::S16
    } else {
        space::S6
    };
    let grid_width = (window_width - 2.0 * page_pad - 8.0).max(160.0);
    let body = match &s.domain.profiles {
        Loadable::Ready(_) => ready_body(s, cx, window_width, min_height, page_pad, grid_width),
        Loadable::Failed(message) => alert_body(error_alert(
            Some("Profiles unavailable".to_owned()),
            message.clone(),
            Some(retry_button()),
        )),
        // `NotLoaded` is the first frame before services start: the same skeleton state as a
        // loading fetch, exactly like Dioxus's `None` resource arm.
        Loadable::NotLoaded | Loadable::Loading => {
            loading_body(window_width, min_height, page_pad, grid_width)
        }
    };

    col()
        .key("profiles-screen")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .on_layout_tx(boot)
        .child(body)
}

/// The ready-data body: grid, unsuccessful response alert, or empty alert.
fn ready_body(
    s: &State,
    cx: &mut Cx<State>,
    window_width: f32,
    min_height: f32,
    page_pad: f32,
    grid_width: f32,
) -> El {
    let Some(data) = s.domain.profiles.ready() else {
        return loading_body(window_width, min_height, page_pad, grid_width);
    };
    if !data.response.success {
        // Dioxus `ProfilesContent`: a 200 with `success: false` is still an error, no retry.
        return alert_body(error_alert(
            Some("Profiles unavailable".to_owned()),
            "Wolf returned an unsuccessful profiles response. Try again once the service is ready."
                .to_owned(),
            None,
        ));
    }

    let profiles = data.profiles();
    let lobbies = &s.domain.lobbies;
    if profiles.is_empty() && lobbies.is_empty() {
        return alert_body(status_alert(
            Some("No profiles found".to_owned()),
            "Create a Wolf profile before launching a Moonlight session.",
            StatusAlertVariant::Info,
            None,
        ));
    }

    let mut cards: Vec<El> = Vec::with_capacity(profiles.len() + lobbies.len());
    for profile in profiles {
        cards.push(profile_card(s, profile, cx));
    }
    for lobby in lobbies {
        cards.push(lobby_card(s, lobby, profiles));
    }

    col()
        .key("profiles-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .on_layout_tx(measure_body)
        .child(
            col()
                .key("profiles-grid-wrap")
                .w_full()
                .min_h(min_height)
                .justify_center()
                .px(page_pad)
                .py(space::S6)
                .child(persona_grid(window_width, grid_width, cards.len(), cards)),
        )
}

fn loading_body(window_width: f32, min_height: f32, page_pad: f32, grid_width: f32) -> El {
    let skeletons = (0..SKELETON_COUNT).map(|_| skeleton_card());
    col()
        .key("profiles-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .on_layout_tx(measure_body)
        .child(
            col()
                .key("profiles-grid-wrap")
                .w_full()
                .min_h(min_height)
                .justify_center()
                .px(page_pad)
                .py(space::S6)
                .child(persona_grid(
                    window_width,
                    grid_width,
                    SKELETON_COUNT,
                    skeletons,
                )),
        )
}

/// The persona card grid, centered and wrapping like the Dioxus `CardGrid`.
///
/// The track width comes from [`crate::theme::card_width`] with the width this screen actually
/// has to lay out in (window minus the page gutters), so it never overflows or wraps ragged.
/// Cells are keyed individually: the shared grid helper used to give every cell the same key.
fn persona_grid(
    window_width: f32,
    grid_width: f32,
    items: usize,
    cards: impl IntoIterator<Item = El>,
) -> El {
    let gap = if window_width >= 1280.0 {
        space::S6
    } else {
        space::S4
    };
    let column = crate::theme::card_width_for(window_width, grid_width, COLUMNS, items);
    row()
        .key("card-grid")
        .w_full()
        .flex_wrap()
        .justify_center()
        .gap(gap)
        .padding(space::S2)
        .children(cards.into_iter().enumerate().map(|(index, card)| {
            col()
                .key(format!("persona-cell/{index}"))
                .w(column)
                .child(card)
        }))
}

/// Center an alert in the body area (`grid place-items-center` in Dioxus).
fn alert_body(alert: El) -> El {
    col()
        .key("profiles-body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .center()
        .padding(space::S8)
        .child(alert)
}

fn error_alert(title: Option<String>, message: String, action: Option<El>) -> El {
    status_alert(title, message, StatusAlertVariant::Error, action)
}

fn retry_button() -> El {
    Button::new("Retry")
        .key(RETRY_KEY)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::Lg)
        .on_press_tx(|s: &mut State, tx: &mut Tx| {
            crate::domain::load_profiles(s);
            tx.instant();
        })
}

// ---------------------------------------------------------------------------
// Persona cards
// ---------------------------------------------------------------------------

fn profile_card(s: &State, profile: &Profile, cx: &Cx<State>) -> El {
    let c = palette();
    let key = profile_key(&profile.id);
    let pin = profile.pin.is_some();
    let label = if pin {
        format!("Unlock {}", profile.name)
    } else {
        format!("Play as {}", profile.name)
    };
    let icon = profile.icon_png_path.trim();
    let icon = (!icon.is_empty()).then_some(icon);
    let profile_id = profile.id.clone();

    let mut content = col().key("persona").w_full().h_full().items_center();
    content = content.child(
        col()
            .key("persona-media")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .justify_center()
            .pt(space::S8)
            .child(crate::images::avatar(
                s,
                cx,
                icon,
                crate::images::AVATAR,
                &profile.name,
            )),
    );
    content = content.child(
        col()
            .key("persona-label")
            .w_full()
            .items_center()
            .px(space::S6)
            .pb(space::S8)
            .child(
                text(profile.name.clone())
                    .key("name")
                    .w_full()
                    .truncate()
                    .align(rune::Align::Center)
                    .font(NAME)
                    .color(c.card_foreground),
            ),
    );
    if pin {
        content = content.child(
            el().key("pin-badge")
                .pin(None, Some(space::S5), Some(space::S5), None)
                .child(badge(BadgeVariant::Neutral, "PIN")),
        );
    }

    let lift = crate::focus::focus_lift(s, &key);
    card_trigger_tx(
        key,
        label,
        move |s: &mut State, tx: &mut Tx| {
            if pin {
                crate::dialogs::open(
                    s,
                    tx,
                    Dialog::ProfilePin {
                        profile_id: profile_id.clone(),
                    },
                );
            } else {
                crate::screens::navigate(
                    s,
                    tx,
                    Screen::ProfileApps {
                        profile_id: profile_id.clone(),
                    },
                );
            }
        },
        content,
    )
    .focus_fill(c.accent)
    .offset(0.0, lift)
}

fn lobby_card(s: &State, lobby: &Lobby, profiles: &[Profile]) -> El {
    let c = palette();
    let key = lobby_key(&lobby.id);
    let name = lobby_name(lobby, profiles);
    let connected = lobby.connected_sessions.len();
    let label = format!("Join {name}");
    let lobby_id = lobby.id.clone();
    let pin = lobby.pin_required;

    let mut content = col().key("persona").w_full().h_full().items_center();
    content = content.child(
        col()
            .key("persona-media")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .justify_center()
            .pt(space::S8)
            .child(group_avatar()),
    );
    content = content.child(
        col()
            .key("persona-label")
            .w_full()
            .items_center()
            .px(space::S6)
            .pb(space::S8)
            .child(
                text(name)
                    .key("name")
                    .w_full()
                    .truncate()
                    .align(rune::Align::Center)
                    .font(NAME)
                    .color(c.card_foreground),
            ),
    );
    content = content.child(
        el().key("players-badge")
            .pin(Some(space::S5), Some(space::S5), None, None)
            .child(badge(
                BadgeVariant::Success,
                format!(
                    "{connected} player{}",
                    if connected == 1 { "" } else { "s" }
                ),
            )),
    );
    if pin {
        content = content.child(
            el().key("pin-badge")
                .pin(None, Some(space::S5), Some(space::S5), None)
                .child(badge(BadgeVariant::Neutral, "PIN")),
        );
    }

    let lift = crate::focus::focus_lift(s, &key);
    card_trigger_tx(
        key,
        label,
        move |s: &mut State, tx: &mut Tx| {
            crate::dialogs::open(
                s,
                tx,
                Dialog::LobbyActions {
                    lobby_id: lobby_id.clone(),
                },
            );
        },
        content,
    )
    .focus_fill(c.accent)
    .offset(0.0, lift)
}

/// Dioxus `lobby_name`: the creator's name in the possessive, else the lobby's own name.
fn lobby_name(lobby: &Lobby, profiles: &[Profile]) -> String {
    let creator = profiles
        .iter()
        .find(|profile| profile.id == lobby.started_by_profile_id)
        .map(|profile| profile.name.as_str());
    match creator {
        Some(creator) if creator.ends_with('s') => format!("{creator}' lobby"),
        Some(creator) => format!("{creator}'s lobby"),
        None => lobby.name.clone(),
    }
}

/// A pinned placeholder card standing in for one profile while the list loads.
fn skeleton_card() -> El {
    let c = palette();
    el().key("persona-skeleton")
        .w_full()
        .aspect_ratio(0.75)
        .radius(radius::XL)
        .border(2.0, c.border)
        .fill(c.card)
        .child(
            col()
                .key("persona")
                .w_full()
                .h_full()
                .items_center()
                .child(
                    col()
                        .key("persona-media")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .items_center()
                        .justify_center()
                        .pt(space::S8)
                        .child(
                            skeleton(crate::images::AVATAR, crate::images::AVATAR)
                                .radius(radius::FULL),
                        ),
                )
                .child(
                    col()
                        .key("persona-label")
                        .w_full()
                        .items_center()
                        .px(space::S6)
                        .pb(space::S8)
                        .child(skeleton(160.0, 40.0)),
                ),
        )
}

/// Dioxus `HiUserGroup`: two people drawn as shapes (no icon font in Rune).
fn group_avatar() -> El {
    let c = palette();
    let back = c.muted_foreground.alpha(0.5);
    let ink = c.muted_foreground;
    let shape = Shape::new()
        .fill(shoulders(64.0, 94.0, 22.0, 49.0, 28), back)
        .fill(circle(64.0, 32.0, 13.0, 24), back)
        .fill(shoulders(36.0, 94.0, 28.0, 40.0, 28), ink)
        .fill(circle(36.0, 38.0, 16.0, 24), ink);
    col()
        .size(crate::images::AVATAR, crate::images::AVATAR)
        .radius(radius::FULL)
        .fill(c.muted)
        .center()
        .a11y_hidden()
        .child(el().size(96.0, 96.0).a11y_hidden().shape(shape))
}

const TAU: f32 = std::f32::consts::TAU;
const PI: f32 = std::f32::consts::PI;

fn circle(cx: f32, cy: f32, r: f32, n: usize) -> Vec<[f32; 2]> {
    (0..n)
        .map(|i| {
            let angle = i as f32 / n as f32 * TAU;
            [cx + r * angle.cos(), cy + r * angle.sin()]
        })
        .collect()
}

/// Upper half of an ellipse, closed along `base_y`: a pair of shoulders.
fn shoulders(cx: f32, base_y: f32, rx: f32, ry: f32, n: usize) -> Vec<[f32; 2]> {
    (0..=n)
        .map(|i| {
            let angle = PI + i as f32 / n as f32 * PI;
            [cx + rx * angle.cos(), base_y + ry * angle.sin()]
        })
        .collect()
}

// ---------------------------------------------------------------------------
// Focus boot and body measurement
// ---------------------------------------------------------------------------

/// Remember the scroll viewport height so the next commit can center a short grid in it
/// (`min-h-full`). Only commits when the height actually changed, so an idle screen stays at
/// zero frames.
fn measure_body(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    let height = rect[3];
    if height > 0.0 && (s.profiles.body_height - height).abs() > 0.5 {
        s.profiles.body_height = height;
        tx.instant();
    }
}

/// First show: focus the first profile (or the first lobby when no profile exists). Also runs
/// after a successful Retry moved focus onto the now-unmounted button. Never fights focus the
/// user (or an arrow press) already has.
fn boot(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    // Dioxus profile viewport padding (`scroll-py-8 sm:scroll-py-12`).
    let margin = if rect[2] >= 1280.0 {
        space::S12
    } else {
        space::S8
    };
    crate::focus::set_scroll_margin(s, "profiles-body", margin);
    let Some(first) = first_focus_key(s) else {
        return;
    };
    let needs_focus = match s.focus.current() {
        None => true,
        Some(current) => current == RETRY_KEY,
    };
    if needs_focus {
        crate::focus::focus_key(s, tx, first);
    }
}

fn first_focus_key(s: &State) -> Option<String> {
    let data = s.domain.profiles_ready()?;
    data.profiles()
        .first()
        .map(|profile| profile_key(&profile.id))
        .or_else(|| s.domain.lobbies.first().map(|lobby| lobby_key(&lobby.id)))
}

// ---------------------------------------------------------------------------
// Scenes (registered in `crate::scenes`)
// ---------------------------------------------------------------------------

/// `profiles`: the fixture profiles plus the multi-user "Alice's lobby", first profile focused.
pub fn scene_profiles(s: &mut State) {
    crate::fixtures::fill(s);
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    if let Some(profile) = crate::fixtures::profiles().profiles.first() {
        s.focus.seed(profile_key(&profile.id));
        rune::scene_focus(profile_key(&profile.id), true);
    }
}

/// `profiles-loading`: the skeleton grid, exactly what the first frame shows before the fetch
/// lands.
pub fn scene_profiles_loading(s: &mut State) {
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    s.domain.profiles.set_loading();
}

/// `profiles-error`: a failed load with the retry action focused.
pub fn scene_profiles_error(s: &mut State) {
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    s.domain.profiles.set_failed(PROFILES_LOAD_ERROR);
    s.focus.seed(RETRY_KEY);
    rune::scene_focus(RETRY_KEY, true);
}

/// `profiles-empty`: a successful, empty profile list and no lobbies.
pub fn scene_profiles_empty(s: &mut State) {
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    s.domain.profiles.set_ready(ProfilesData::default());
    s.domain.lobbies.clear();
}

/// `profiles-lobby`: two profiles and two multi-user lobbies in one row, the second lobby
/// focused, so the lobby card, player and PIN badges and lobby focus are all visible at once.
pub fn scene_profiles_lobby(s: &mut State) {
    crate::fixtures::fill(s);
    s.images.fixtures = true;
    s.screen = Screen::Profiles;
    if let Some(data) = s.domain.profiles.ready_mut() {
        data.response.profiles.truncate(2);
    }
    let mut party = crate::fixtures::lobbies()
        .into_iter()
        .find(|lobby| lobby.multi_user)
        .expect("fixture has a multi-user lobby");
    party.id = "fixture-lobby-party".to_string();
    party.name = "Stress's lobby".to_string();
    party.started_by_profile_id = crate::fixtures::STRESS_PROFILE_ID.to_string();
    party.pin_required = false;
    party.connected_sessions = vec![
        "party-1".to_string(),
        "party-2".to_string(),
        "party-3".to_string(),
    ];
    s.domain.lobbies.push(party);
    s.focus.seed(lobby_key("fixture-lobby-party"));
    rune::scene_focus(lobby_key("fixture-lobby-party"), true);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::focus::NavDirection;
    use rune::{App, AppSpec, ElementInfo, Env, Runtime};

    fn fixture_state() -> State {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        s.images.fixtures = true;
        s.screen = Screen::Profiles;
        s
    }

    fn profiles_runtime() -> Runtime<State> {
        let mut rt = Runtime::new(fixture_state(), view, (1280.0, 720.0), Env::new(true, 1.0));
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..20 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn elem(rt: &Runtime<State>, key: &str) -> ElementInfo {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("element {key:?} missing"))
    }

    fn focused(rt: &Runtime<State>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    #[test]
    fn first_show_focuses_the_first_profile() {
        let rt = profiles_runtime();

        assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));
        assert!(
            elem(&rt, "profiles/card/alice").focusable,
            "profile cards are gamepad targets"
        );
        assert!(
            elem(&rt, "profiles/lobby/fixture-lobby-coop").focusable,
            "the multi-user lobby is a gamepad target"
        );
    }

    #[test]
    fn pressing_an_unlocked_profile_opens_its_apps() {
        let mut rt = profiles_runtime();

        rt.click("profiles/card/alice");

        assert_eq!(
            rt.state.screen,
            Screen::ProfileApps {
                profile_id: "alice".to_string()
            }
        );
        assert_eq!(rt.state.dialogs.open, None);
    }

    #[test]
    fn pressing_a_pin_profile_opens_the_pin_dialog() {
        let mut rt = profiles_runtime();

        rt.click("profiles/card/bob");

        assert_eq!(
            rt.state.dialogs.open,
            Some(Dialog::ProfilePin {
                profile_id: "bob".to_string()
            })
        );
        assert_eq!(
            rt.state.screen,
            Screen::Profiles,
            "the PIN gate stays on profiles"
        );
    }

    #[test]
    fn pressing_a_lobby_opens_the_lobby_dialog() {
        let mut rt = Runtime::new(fixture_state(), view, (1920.0, 1080.0), Env::new(true, 1.0));
        settle(&mut rt);
        rt.click("profiles/lobby/fixture-lobby-coop");

        assert_eq!(
            rt.state.dialogs.open,
            Some(Dialog::LobbyActions {
                lobby_id: "fixture-lobby-coop".to_string()
            })
        );
    }

    #[test]
    fn right_arrow_moves_focus_between_two_persona_cards() {
        let mut rt = profiles_runtime();
        rt.update(|s, tx| crate::focus::focus_key(s, tx, "profiles/card/alice"));
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));

        assert!(
            rt.update_if(|s, tx| crate::focus::move_focus(s, tx, NavDirection::Right)),
            "Right moves off the first card"
        );
        settle(&mut rt);

        assert_eq!(focused(&rt).as_deref(), Some("profiles/card/bob"));
        assert_eq!(rt.state.focus.current(), Some("profiles/card/bob"));
    }

    #[test]
    fn retry_from_the_error_state_starts_a_new_load() {
        let app = App::new(AppSpec::new(
            "profiles-retry",
            (1280.0, 720.0),
            State::default,
            view,
        ));
        let handle = app.handle();
        let mut rt = app.headless_runtime((1280.0, 720.0), Env::new(true, 1.0));
        rt.update(|s, _tx| {
            crate::fixtures::fill(s);
            s.images.fixtures = true;
            s.screen = Screen::Profiles;
            s.domain.profiles.set_failed("offline (test)");
            s.api = Some(crate::api::Api::start(handle.clone()));
        });
        settle(&mut rt);
        assert!(
            elem(&rt, RETRY_KEY).focusable,
            "the retry action takes focus"
        );

        rt.click(RETRY_KEY);

        // The retry went through `domain::load_profiles`: either it is in flight or the
        // (offline) request already came back as the domain's own load error. Both prove the
        // domain was called; the seeded test message is gone.
        match &rt.state.domain.profiles {
            Loadable::Loading => {}
            Loadable::Failed(message) => {
                assert_eq!(message, PROFILES_LOAD_ERROR);
            }
            other => panic!("retry did not start a profiles load: {other:?}"),
        }
    }

    #[test]
    fn empty_profile_list_shows_the_info_alert() {
        let mut s = State::default();
        s.screen = Screen::Profiles;
        s.domain.profiles.set_ready(ProfilesData::default());
        let mut rt = Runtime::new(s, view, (1280.0, 720.0), Env::new(true, 1.0));
        settle(&mut rt);

        let alert = elem(&rt, "status-alert");
        assert_eq!(alert.role, "alert");
        assert!(
            rt.elements().iter().any(|e| e.text.as_deref()
                == Some("Create a Wolf profile before launching a Moonlight session.")),
            "empty-state copy is shown"
        );
    }
}
