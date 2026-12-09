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

use rune::{Color, Cx, El, ScrollSpec, Shape, TextStyle, Tx, col, el, row, text};
use wolf_api::lobbies::Lobby;
use wolf_api::types::Profile;

use crate::dialogs::Dialog;
use crate::domain::Loadable;
use crate::domain::profiles::{PROFILES_LOAD_ERROR, ProfilesData};
use crate::state::{Screen, State};
use crate::theme::{bp, palette, radius, space, type_};
use crate::ui::{
    BadgeVariant, Button, ButtonSize, ButtonVariant, StatusAlertVariant, badge, card_trigger_tx,
    pulse, skeleton_still, status_alert,
};

/// Per-screen state owned by this view.
#[derive(Default)]
pub struct ProfilesState {
    /// Height of the scroll viewport, measured on layout. The grid wrapper uses it as a minimum
    /// so a short list is centered vertically (`min-h-full` in Dioxus) while a long list still
    /// scrolls. `0.0` until the first layout.
    pub body_height: f32,
    /// The first ready grid has already taken initial focus. Profiles can arrive after the
    /// shell's first layout (live data), so the grid itself resolves focus the first time it is
    /// laid out and never steals it again.
    pub focus_booted: bool,
}

/// Dioxus passes `columns: 5` to `CardGrid`, which caps the grid's `max-width` at
/// `22rem * 5 + 2rem * 4` and therefore the track count at five. Narrow windows fit fewer,
/// exactly like Tailwind's `auto-fit, minmax(18rem, 22rem)`.
const COLUMNS: usize = 5;

/// Dioxus `CardGrid` inline `max-width: min(100%, calc(22rem * 5 + 2rem * 4))` at the 16 pt
/// root: `352 * 5 + 32 * 4`. The grid never gets wider than this, even on ultra-wide screens.
const GRID_MAX_WIDTH: f32 = 352.0 * COLUMNS as f32 + 32.0 * (COLUMNS as f32 - 1.0);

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
    // Dioxus's section padding (`px-6 sm:px-16`) and the grid's own `p-2 sm:p-4 md:p-5`.
    let window_width = cx.window_size().0;
    let page_pad = if window_width >= 1280.0 {
        space::S16
    } else {
        space::S6
    };
    let (gap, grid_pad) = grid_metrics(window_width);
    // CSS Grid sizes its auto-repeat tracks from the grid container's *content* box: the window
    // minus the section's page padding (`px-6 sm:px-16`), clamped by `CardGrid`'s inline
    // `max-width: min(100%, 22rem * 5 + 2rem * 4)`, then minus its own padding
    // (`p-2 sm:p-4 md:p-5`). The scroll viewport hides its scrollbar, so no gutter is reserved.
    let grid_box = (window_width - 2.0 * page_pad).min(GRID_MAX_WIDTH);
    let grid_width = (grid_box - 2.0 * grid_pad).max(160.0);
    let body = match &s.domain.profiles {
        Loadable::Ready(_) => ready_body(
            s,
            cx,
            window_width,
            min_height,
            page_pad,
            gap,
            grid_pad,
            grid_width,
        ),
        Loadable::Failed(message) => alert_body(error_alert(
            Some("Profiles unavailable".to_owned()),
            message.clone(),
            Some(retry_button()),
        )),
        // `NotLoaded` is the first frame before services start: the same skeleton state as a
        // loading fetch, exactly like Dioxus's `None` resource arm.
        Loadable::NotLoaded | Loadable::Loading => loading_body(
            window_width,
            min_height,
            page_pad,
            gap,
            grid_pad,
            grid_width,
        ),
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
#[allow(clippy::too_many_arguments)]
fn ready_body(
    s: &State,
    cx: &mut Cx<State>,
    window_width: f32,
    min_height: f32,
    page_pad: f32,
    gap: f32,
    grid_pad: f32,
    grid_width: f32,
) -> El {
    let Some(data) = s.domain.profiles.ready() else {
        return loading_body(
            window_width,
            min_height,
            page_pad,
            gap,
            grid_pad,
            grid_width,
        );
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
        cards.push(profile_card(s, profile, cx, window_width));
    }
    for lobby in lobbies {
        cards.push(lobby_card(s, lobby, profiles, window_width));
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
                .py(space::S10)
                // The first laid-out grid resolves initial focus: with live data the profiles
                // arrive after the shell's first layout, so the shell could only have focused
                // header chrome. Dioxus autofocuses the first card when it mounts.
                .on_layout_tx(boot_ready)
                .child(persona_grid(window_width, grid_width, gap, grid_pad, cards)),
        )
}

fn loading_body(
    window_width: f32,
    min_height: f32,
    page_pad: f32,
    gap: f32,
    grid_pad: f32,
    grid_width: f32,
) -> El {
    let skeletons = (0..grid_capacity(window_width, grid_width, gap))
        .map(|index| skeleton_card(index, window_width));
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
                .py(space::S10)
                .child(persona_grid(
                    window_width,
                    grid_width,
                    gap,
                    grid_pad,
                    skeletons,
                )),
        )
}

/// Dioxus `CardGrid` gap and padding at this width: `gap-4 p-2`, `sm:gap-6 sm:p-4`,
/// `md:gap-8 md:p-5` (the `sm`/`md` breakpoints are 1280 and 1536).
fn grid_metrics(window_width: f32) -> (f32, f32) {
    if window_width >= 1536.0 {
        (space::S8, space::S5)
    } else if window_width >= 1280.0 {
        (space::S6, space::S4)
    } else {
        (space::S4, space::S2)
    }
}

/// The persona card grid, centered and wrapping exactly like the Dioxus `CardGrid`.
///
/// Dioxus lays out `repeat(auto-fit, minmax(18rem, 22rem))`. CSS Grid sizes an auto-repeated
/// track count from the repeat's **maximum** track size when that bound is definite
/// (`22rem` at `sm:`), then collapses the tracks no card occupies. At 1920 the 1792 pt viewport
/// minus `p-5` leaves 1752 pt of content: four 352 pt tracks fit (four tracks need 1504 pt,
/// five need 1888 pt), so the four cards are 352 wide at x=208/592/976/1360. A fifth card does
/// not squeeze them to 324 pt; it wraps to the next row.
///
/// `justify-content: center` centers the whole track block, and every card keeps its column, so
/// a short last row is left-aligned inside that block: the fifth card sits under the first card
/// (x=208), it is not centered under the row. Building explicit rows around one centered block
/// reproduces both behaviours; `flex-wrap` would center each row independently.
fn persona_grid(
    window_width: f32,
    grid_width: f32,
    gap: f32,
    grid_pad: f32,
    cards: impl IntoIterator<Item = El>,
) -> El {
    let cards: Vec<El> = cards.into_iter().collect();
    // The track count comes from the available width; the block width comes from the tracks
    // cards actually occupy (`auto-fit` collapses the rest).
    let columns = grid_capacity(window_width, grid_width, gap);
    let occupied = cards.len().clamp(1, columns);
    let column = track_width(window_width, grid_width, occupied, gap);
    let block_width = column * occupied as f32 + gap * occupied.saturating_sub(1) as f32;

    let mut rows: Vec<El> = Vec::new();
    let mut current: Vec<El> = Vec::new();
    for (index, card) in cards.into_iter().enumerate() {
        current.push(
            col()
                .key(format!("persona-cell/{index}"))
                .w(column)
                .child(card),
        );
        if current.len() == columns {
            rows.push(row().gap(gap).children(std::mem::take(&mut current)));
        }
    }
    if !current.is_empty() {
        rows.push(row().gap(gap).children(current));
    }

    col()
        .key("card-grid")
        .w_full()
        .items_center()
        .padding(grid_pad)
        // A lobby (or profile) landing later adds cards and grows this grid, while the wrapper
        // above keeps its min-height and does not re-report. Refresh the focus snapshot here so
        // the new card is a target for the next arrow press.
        .on_layout_tx(crate::focus::refresh_on_layout)
        .child(
            col()
                .key("card-grid-tracks")
                .w(block_width)
                .gap(gap)
                .items_start()
                .children(rows),
        )
}

/// `minmax()` bounds for one card track: `minmax(min(100%, 14rem), 18rem)` below `sm:` and
/// `minmax(18rem, 22rem)` at `sm:` and up (the body rem stays 16 pt at every resolution).
fn track_bounds(window_width: f32) -> (f32, f32) {
    if crate::theme::bp::sm(window_width) {
        (288.0, 352.0)
    } else {
        (224.0, 288.0)
    }
}

/// Width of one occupied `auto-fit` track at this window width and card count.
///
/// CSS first gives the grid [`grid_capacity`] tracks, collapses the empty ones, then shares the
/// row's free space equally across the occupied tracks up to the track maximum. The result is
/// floored so competing fractional tracks cannot overflow the row.
fn track_width(window_width: f32, content_width: f32, occupied: usize, gap: f32) -> f32 {
    let (min_w, max_w) = track_bounds(window_width);
    let avail = content_width.max(80.0);
    let n = occupied.max(1) as f32;
    ((avail - gap * (n - 1.0)) / n).clamp(min_w, max_w).floor()
}

/// How many card tracks Dioxus's `repeat(auto-fit, minmax( … ))` creates at this width.
///
/// Per CSS Grid's auto-repetition rule, the count treats each repeated track as its **maximum**
/// track sizing function when that function is definite:
/// `floor((content + gap) / (max_track + gap))`, not the min track size. `minmax(288px, 352px)`
/// therefore fits four tracks in 1752 pt (not five), which is what WebKitGTK renders. The loading
/// skeleton renders this many placeholder cards, so a full row reserves the loaded row's tracks.
fn grid_capacity(window_width: f32, content_width: f32, gap: f32) -> usize {
    let (_, max_w) = track_bounds(window_width);
    let avail = content_width.max(80.0);
    (((avail + gap) / (max_w + gap)).floor().max(1.0) as usize).min(COLUMNS)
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

fn profile_card(s: &State, profile: &Profile, cx: &Cx<State>, window_width: f32) -> El {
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
    content = content.child(persona_media(
        window_width,
        match icon {
            Some(path) => {
                crate::images::avatar(s, cx, Some(path), crate::images::AVATAR, &profile.name)
            }
            // Dioxus `HiUser` fallback: a person silhouette on a muted circle.
            None => person_avatar(),
        },
    ));
    content = content.child(persona_label(
        window_width,
        text(profile.name.clone())
            .key("name")
            .w_full()
            .truncate()
            .align(rune::Align::Center)
            .font(NAME)
            .color(c.card_foreground),
    ));
    if pin {
        content = content.child(
            el().key("pin-badge")
                .pin(None, Some(space::S5), Some(space::S5), None)
                .child(pin_badge()),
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

fn lobby_card(s: &State, lobby: &Lobby, profiles: &[Profile], window_width: f32) -> El {
    let c = palette();
    let key = lobby_key(&lobby.id);
    let name = lobby_name(lobby, profiles);
    let connected = lobby.connected_sessions.len();
    let label = format!("Join {name}");
    let lobby_id = lobby.id.clone();
    let pin = lobby.pin_required;

    let mut content = col().key("persona").w_full().h_full().items_center();
    content = content.child(persona_media(window_width, group_avatar()));
    content = content.child(persona_label(
        window_width,
        text(name)
            .key("name")
            .w_full()
            .truncate()
            .align(rune::Align::Center)
            .font(NAME)
            .color(c.card_foreground),
    ));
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
                .child(pin_badge()),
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

/// Dioxus's default avatar (`HiUser`): a person silhouette on the muted circle.
fn person_avatar() -> El {
    let c = palette();
    let ink = c.muted_foreground;
    // Matching the `h-24 w-24` icon inside the 176 pt circle: 28 pt head, 68 pt shoulders,
    // shoulders rising 32 pt from the circle's lower third.
    let shape = Shape::new()
        .fill(circle(88.0, 65.0, 14.0, 32), ink)
        .fill(shoulders(88.0, 121.0, 34.0, 32.0, 32), ink);
    col()
        .size(crate::images::AVATAR, crate::images::AVATAR)
        .radius(radius::FULL)
        .fill(c.muted)
        .center()
        .a11y_hidden()
        .child(
            el().size(crate::images::AVATAR, crate::images::AVATAR)
                .a11y_hidden()
                .shape(shape),
        )
}

/// The Dioxus PIN badge: the neutral pill plus the `HiLockClosed` mark before the label.
fn pin_badge() -> El {
    let c = palette();
    el().h_fit()
        .center()
        .gap(space::S1_5)
        .px(space::S3)
        .py(space::S1)
        .radius(radius::FULL)
        .fill(c.background.alpha(0.5))
        .border(1.0, c.border)
        .a11y_hidden()
        .child(lock_icon(14.0, c.muted_foreground))
        .child(
            text("PIN")
                .key("label")
                .font(type_::BADGE)
                .color(c.muted_foreground)
                .text_case(rune::TextCase::Uppercase)
                .truncate(),
        )
}

/// `HiLockClosed` at badge size: a solid body under an open shackle.
fn lock_icon(size: f32, color: Color) -> El {
    let cx = size * 0.5;
    let cy = size * 0.46;
    let r = size * 0.23;
    let shackle: Vec<[f32; 2]> = (0..=12)
        .map(|i| {
            let angle = PI + i as f32 / 12.0 * PI;
            [cx + r * angle.cos(), cy + r * angle.sin()]
        })
        .collect();
    el().size(size, size)
        .a11y_hidden()
        .child(
            el().absolute(0.0, 0.0)
                .size(size, size)
                .a11y_hidden()
                .shape(Shape::new().stroke(shackle, size * 0.13, color)),
        )
        .child(
            el().key("body")
                .absolute(size * 0.16, size * 0.45)
                .size(size * 0.68, size * 0.45)
                .radius(size * 0.1)
                .fill(color),
        )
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

/// Dioxus `PersonaCardMedia`: the avatar area above the name, `flex-1` centered with
/// `pt-8 sm:pt-12 md:pt-16`. The `pb-6` is the avatar's Dioxus `mb-6`, which lifts the circle
/// 12 pt inside the growing row.
fn persona_media(window_width: f32, content: El) -> El {
    col()
        .key("persona-media")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .pt(bp::at(window_width, 32.0, 48.0, 64.0, 64.0, 64.0, 64.0))
        .pb(space::S6)
        .child(content)
}

/// Dioxus `PersonaCardLabel`: `px-6 pb-12 sm:px-8`.
fn persona_label(window_width: f32, content: El) -> El {
    col()
        .key("persona-label")
        .w_full()
        .items_center()
        .px(bp::at(window_width, 24.0, 32.0, 32.0, 32.0, 32.0, 32.0))
        .pb(space::S12)
        .child(content)
}

/// A pinned placeholder card standing in for one profile while the list loads.
///
/// Mirrors the Dioxus `PersonaCardSkeleton`: one `animate-pulse` on the whole card, with the
/// avatar and name blocks static at the exact boxes the loaded card puts them in (so nothing
/// jumps when the profiles arrive). Dioxus draws the pulse on the card, not on each block: the
/// whole surface fades as one, avoiding the nested-opacity flicker a per-piece pulse would add.
fn skeleton_card(index: usize, window_width: f32) -> El {
    let c = palette();
    pulse(
        el().key(format!("persona-skeleton/{index}"))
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
                    .child(persona_media(
                        window_width,
                        skeleton_still(crate::images::AVATAR, crate::images::AVATAR)
                            .radius(radius::FULL),
                    ))
                    .child(persona_label(window_width, skeleton_still(160.0, 40.0))),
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
    if s.screen != Screen::Profiles {
        return;
    }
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
    // A layout report can arrive after this route was left (a screen switch commits first); a
    // stale boot must not move the next screen's focus.
    if s.screen != Screen::Profiles {
        return;
    }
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
    crate::focus::refresh_on_layout(s, rect, tx);
}

/// First layout of the ready grid. With live data the profiles arrive after the shell's first
/// layout, so the only focusable element then was header chrome (Dioxus autofocuses the first
/// card as soon as it mounts). Take focus only when it is still on the header chrome; a card the
/// user already focused (scene seeds, Back-restored focus) wins.
fn boot_ready(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    if s.screen != Screen::Profiles || s.profiles.focus_booted {
        return;
    }
    let Some(first) = first_focus_key(s) else {
        return;
    };
    s.profiles.focus_booted = true;
    let take = match s.focus.current() {
        None => true,
        Some(current) => current == RETRY_KEY || current.starts_with("shell/"),
    };
    if take {
        crate::focus::focus_key(s, tx, first);
    }
    crate::focus::refresh_on_layout(s, rect, tx);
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
    fn late_profiles_take_initial_focus_from_the_header_chrome() {
        // The live-data first frame: no profiles yet, so the shell's first-layout focus hook can
        // only land on the header's End session button. When the fetch lands, the first profile
        // card must take focus (Dioxus autofocuses it on mount).
        fn app_view(s: &State, cx: &mut Cx<State>) -> El {
            crate::screens::view(s, cx)
        }

        let mut rt = Runtime::new(
            State::default(),
            app_view,
            (1280.0, 720.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);
        assert_eq!(
            focused(&rt).as_deref(),
            Some("shell/session"),
            "while loading, header chrome is the only focusable"
        );

        rt.update(|s, _tx| crate::fixtures::fill_profiles(s));
        settle(&mut rt);

        assert_eq!(
            focused(&rt).as_deref(),
            Some("profiles/card/alice"),
            "profiles arriving after the first layout focus the first card"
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
        // Dioxus `focus-visible:-top-1`: the newly focused card rides 4 pt above its row.
        assert_eq!(
            elem(&rt, "profiles/card/bob").rect[1] + 4.0,
            elem(&rt, "profiles/card/empty").rect[1],
            "the focused card lifts above the unfocused one"
        );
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

    fn runtime_at(width: f32, height: f32, scene: fn(&mut State)) -> Runtime<State> {
        let mut s = State::default();
        s.images.fixtures = true;
        scene(&mut s);
        let mut rt = Runtime::new(s, view, (width, height), Env::new(true, 1.0));
        settle(&mut rt);
        rt
    }

    fn nth_with_key(rt: &Runtime<State>, key: &str, index: usize) -> ElementInfo {
        rt.elements()
            .into_iter()
            .filter(|e| e.key.as_deref() == Some(key))
            .nth(index)
            .unwrap_or_else(|| panic!("element {key:?} #{index} missing"))
    }

    /// A rect relative to its card's top-left, so a focused card's 4 pt lift cancels out.
    fn relative(rect: [f32; 4], card: [f32; 4]) -> [f32; 4] {
        [rect[0] - card[0], rect[1] - card[1], rect[2], rect[3]]
    }

    /// The profiles fixture with no lobbies: one full row of profile cards.
    fn scene_profiles_four(s: &mut State) {
        super::scene_profiles(s);
        s.domain.lobbies.clear();
    }

    fn cells(rt: &Runtime<State>) -> Vec<ElementInfo> {
        rt.elements()
            .into_iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|k| k.starts_with("persona-cell/"))
            })
            .collect()
    }

    fn approx(actual: f32, expected: f32, what: &str) {
        assert!(
            (actual - expected).abs() < 0.75,
            "{what}: got {actual}, expected {expected}"
        );
    }

    #[test]
    fn loading_skeletons_occupy_the_loaded_grid_cells() {
        let loading = runtime_at(1920.0, 1080.0, scene_profiles_loading);
        let loaded = runtime_at(1920.0, 1080.0, scene_profiles);

        // WebKitGTK fits four 22 rem tracks at 1920 (see `card_columns_match_the_webkit_grid`).
        let capacity = grid_capacity(
            1920.0,
            1920.0 - 2.0 * space::S16 - 2.0 * space::S5,
            space::S8,
        );
        assert_eq!(capacity, 4);

        // The skeleton reserves exactly one full row of the loaded grid. The fixture has four
        // profiles plus Alice's multi-user lobby, so the loaded grid wraps a fifth card onto a
        // second row (the skeleton cannot reserve a row count it does not know yet).
        let loaded_cells = cells(&loaded);
        assert_eq!(
            loaded_cells.len(),
            5,
            "four profiles + the multi-user lobby"
        );
        let skeletons: Vec<ElementInfo> = (0..capacity)
            .map(|index| elem(&loading, &format!("persona-skeleton/{index}")))
            .collect();
        assert_eq!(
            skeletons.len(),
            capacity,
            "one placeholder per loaded track in the first row"
        );

        for index in 0..capacity {
            let skeleton = &skeletons[index];
            let loaded_cell = &loaded_cells[index];
            // Horizontal track geometry must match; the y differs only because the loaded grid
            // has a second row and is re-centred vertically as a taller block.
            assert_eq!(
                [skeleton.rect[0], skeleton.rect[2], skeleton.rect[3]],
                [
                    loaded_cell.rect[0],
                    loaded_cell.rect[2],
                    loaded_cell.rect[3]
                ],
                "skeleton {index}: same track x, width and aspect box as the loaded cell"
            );
            // Per-card content sits where the loaded card puts it (the focused card lifts 4 pt).
            let loaded_card = loaded
                .elements()
                .into_iter()
                .find(|e| {
                    e.key.as_deref().is_some_and(|k| {
                        k.starts_with("profiles/card/") || k.starts_with("profiles/lobby/")
                    }) && (e.rect[0] - loaded_cell.rect[0]).abs() < 0.5
                })
                .expect("loaded card at the cell");
            for key in ["persona-media", "persona-label"] {
                let skeleton_box = relative(nth_with_key(&loading, key, index).rect, skeleton.rect);
                let loaded_box = relative(nth_with_key(&loaded, key, index).rect, loaded_card.rect);
                for (slot, (got, want)) in skeleton_box.iter().zip(loaded_box).enumerate() {
                    approx(*got, want, &format!("skeleton {index}: {key} box[{slot}]"));
                }
            }
        }
    }

    /// The WebKitGTK grid measurements this port must reproduce: four 22 rem tracks at 1920
    /// (not five squeezed ones), the wrapped card keeping its column.
    #[test]
    fn card_columns_match_the_webkit_grid() {
        // Four profiles: one row of 352 pt cards, centred at x=208.
        let four = cells(&runtime_at(1920.0, 1080.0, scene_profiles_four));
        assert_eq!(four.len(), 4);
        for (index, x) in [208.0, 592.0, 976.0, 1360.0].into_iter().enumerate() {
            approx(four[index].rect[0], x, &format!("four-card x[{index}]"));
            approx(four[index].rect[2], 352.0, &format!("four-card w[{index}]"));
            approx(
                four[index].rect[1],
                four[0].rect[1],
                "four cards share a row",
            );
        }

        // Four profiles + Alice's lobby at 1920: the lobby wraps to row 2 under Alice.
        let five = cells(&runtime_at(1920.0, 1080.0, scene_profiles));
        assert_eq!(five.len(), 5);
        for (index, x) in [208.0, 592.0, 976.0, 1360.0].into_iter().enumerate() {
            approx(five[index].rect[0], x, &format!("five-card x[{index}]"));
            approx(five[index].rect[2], 352.0, &format!("five-card w[{index}]"));
            approx(five[index].rect[1], five[0].rect[1], "first row shares y");
        }
        approx(five[4].rect[0], 208.0, "the wrapped lobby keeps column 1");
        approx(
            five[4].rect[2],
            352.0,
            "the wrapped lobby keeps the 352 pt track",
        );
        approx(
            five[4].rect[1],
            five[0].rect[1] + 352.0 * 4.0 / 3.0 + space::S8,
            "the wrapped lobby is one row below the first",
        );

        // 1280 (`sm:gap-6`, `p-4`): three tracks, 352 wide, at x=88/464/840; wrap keeps column.
        let small = cells(&runtime_at(1280.0, 720.0, scene_profiles));
        for (index, x) in [88.0, 464.0, 840.0].into_iter().enumerate() {
            approx(small[index].rect[0], x, &format!("1280 x[{index}]"));
            approx(small[index].rect[2], 352.0, &format!("1280 w[{index}]"));
        }
        approx(small[3].rect[0], 88.0, "1280 wrap keeps column 1");
        approx(small[4].rect[0], 464.0, "1280 wrap keeps column 2");

        // 2560: the grid caps at `22rem * 5 + 2rem * 4`, four tracks at x=528/912/1296/1680.
        let wide = cells(&runtime_at(2560.0, 1440.0, scene_profiles));
        for (index, x) in [528.0, 912.0, 1296.0, 1680.0].into_iter().enumerate() {
            approx(wide[index].rect[0], x, &format!("2560 x[{index}]"));
            approx(wide[index].rect[2], 352.0, &format!("2560 w[{index}]"));
        }
        approx(wide[4].rect[0], 528.0, "2560 wrap keeps column 1");
    }

    #[test]
    fn grid_capacity_matches_webkit_autofit_track_counts() {
        // Track counts measured in WebKitGTK 2.54 with the exact Dioxus class chain (five, six
        // or nine cards all draw the same tracks; the extras wrap).
        for (width, gap, pad, expected) in [
            (1280.0, space::S6, space::S4, 3),
            (1536.0, space::S8, space::S5, 3),
            (1920.0, space::S8, space::S5, 4),
            (2560.0, space::S8, space::S5, 4),
            (3840.0, space::S8, space::S5, 4),
        ] {
            let grid_box = (width - 2.0 * space::S16).min(GRID_MAX_WIDTH);
            assert_eq!(
                grid_capacity(width, grid_box - 2.0 * pad, gap),
                expected,
                "{width}: tracks"
            );
        }
    }

    #[test]
    fn down_from_alice_reaches_the_wrapped_lobby_at_1920() {
        let mut rt = runtime_at(1920.0, 1080.0, scene_profiles);
        rt.update(|s, tx| crate::focus::focus_key(s, tx, "profiles/card/alice"));
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("profiles/card/alice"));

        assert!(
            rt.update_if(|s, tx| crate::focus::move_focus(s, tx, NavDirection::Down)),
            "Down leaves the first row instead of dead-ending"
        );
        settle(&mut rt);

        assert_eq!(
            focused(&rt).as_deref(),
            Some("profiles/lobby/fixture-lobby-coop"),
            "Down from Alice lands on the lobby wrapped below her"
        );
    }

    #[test]
    fn the_skeleton_pulse_stops_when_profiles_arrive() {
        let mut s = State::default();
        s.images.fixtures = true;
        s.screen = Screen::Profiles;
        s.domain.profiles.set_loading();
        let mut rt = Runtime::new(s, view, (1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);
        assert!(rt.animating, "the skeleton card pulses while loading");
        assert!(rt.frame(1.0), "a pulsing skeleton draws a frame");

        rt.update(|s, _tx| {
            s.domain.profiles.set_ready(ProfilesData {
                response: crate::fixtures::profiles(),
            });
            s.domain.lobbies.clear();
        });
        // Rune cools a removed loop over ~0.24 s, then the loaded screen is idle.
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
        assert!(!rt.animating, "the pulse is gone with the skeletons");
        assert!(
            rt.wake_deadline().is_none(),
            "a loaded profiles screen schedules no wake"
        );
        for i in 0..60 {
            assert!(
                !rt.frame(1.0 / 60.0),
                "frame {i}: nothing redraws after the profiles load"
            );
        }
    }
}
