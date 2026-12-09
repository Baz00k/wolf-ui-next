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
//! Scenes prove every state; see `crate::dev::scenes::profiles` for the `profiles*` rows.

use rune::{Cx, El, ScrollSpec, TextStyle, Tx, col, el, row, text};
use wolf_api::lobbies::Lobby;
use wolf_api::types::Profile;

use crate::dialogs::Dialog;
use crate::domain::Loadable;
use crate::state::{Screen, State};
use crate::theme::{bp, palette, radius, space, type_};
use crate::ui::icon::{Icon, icon};
use crate::ui::interactive::Confirm;
use crate::ui::{
    BadgeVariant, Button, ButtonSize, ButtonVariant, StatusAlertVariant, badge_with_icon,
    card_trigger, pulse, skeleton_still, status_alert,
};

/// Per-screen state owned by this view.
#[derive(Default)]
pub struct ProfilesState {
    /// Height of the scroll viewport, measured on layout. The grid wrapper uses it as a minimum
    /// so a short list is centered vertically (`min-h-full` in Dioxus) while a long list still
    /// scrolls. `0.0` until the first layout.
    pub body_height: f32,
}

/// Dioxus passes `columns: 5` to `CardGrid`, which caps the grid's `max-width` at
/// `22rem * 5 + 2rem * 4` and therefore the track count at five. Narrow windows fit fewer,
/// exactly like Tailwind's `auto-fit, minmax(18rem, 22rem)`.
const COLUMNS: usize = 5;

/// Dioxus `CardGrid` inline `max-width: min(100%, calc(22rem * 5 + 2rem * 4))` at the 16 pt
/// root: `352 * 5 + 32 * 4`. The grid never gets wider than this, even on ultra-wide screens.
const GRID_MAX_WIDTH: f32 = 352.0 * COLUMNS as f32 + 32.0 * (COLUMNS as f32 - 1.0);

/// Focus key of the error-state retry button.
pub(crate) const RETRY_KEY: &str = "profiles/retry";

/// `text-4xl font-bold tracking-tight`: names are read from a couch.
const NAME: TextStyle = TextStyle::new(36.0, 700.0).lh(40.0).tracking(-0.9);

pub(crate) fn profile_key(id: &str) -> String {
    format!("profiles/card/{id}")
}

pub(crate) fn lobby_key(id: &str) -> String {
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
        .on_layout_tx(layout_screen)
        .child(body)
}

/// The ready-data body: grid, unsuccessful response alert, or empty alert.
fn ready_body(
    s: &State,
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
        cards.push(profile_card(s, profile, window_width));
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
                // The laid-out grid is the entry focus arriving: with live data the profiles
                // arrive after the shell's first layout, so the shell could only have focused
                // header chrome (or Retry). Dioxus autofocuses the first card when it mounts.
                .on_layout_tx(grid_ready)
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
        // Dioxus's Retry keeps `Button`'s default `action_label`.
        .confirm(Confirm::Verb("Select"))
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

fn profile_card(s: &State, profile: &Profile, window_width: f32) -> El {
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
                crate::images::avatar(s, Some(path), crate::images::AVATAR, &profile.name)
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
    card_trigger(
        key,
        label,
        move |s: &mut State, tx: &mut Tx| {
            if pin {
                crate::dialogs::open(s, tx, Dialog::profile_pin(profile_id.clone()));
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
            .child(badge_with_icon(
                BadgeVariant::Success,
                Some(Icon::UserGroup),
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
    card_trigger(
        key,
        label,
        move |s: &mut State, tx: &mut Tx| {
            crate::dialogs::open(s, tx, Dialog::lobby_actions(lobby_id.clone()));
        },
        content,
    )
    .offset(0.0, lift)
}

/// Dioxus's default avatar (`HiUser`): the solid person on the muted 176 pt circle, as a
/// `h-24 w-24` icon (`mb-2`, so it sits 4 pt above the circle's centre).
fn person_avatar() -> El {
    let c = palette();
    avatar(icon(Icon::User, 96.0, c.muted_foreground))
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
        .child(icon(Icon::LockClosed, 14.0, c.muted_foreground))
        .child(
            text("PIN")
                .key("label")
                .font(type_::BADGE)
                .color(c.muted_foreground)
                .text_case(rune::TextCase::Uppercase)
                .truncate(),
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
        .pt(bp::at(window_width, 32.0, 48.0, 64.0, 64.0))
        .pb(space::S6)
        .child(content)
}

/// Dioxus `PersonaCardLabel`: `px-6 pb-12 sm:px-8`.
fn persona_label(window_width: f32, content: El) -> El {
    col()
        .key("persona-label")
        .w_full()
        .items_center()
        .px(bp::at(window_width, 24.0, 32.0, 32.0, 32.0))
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

/// Dioxus `HiUserGroup`: the solid group on the muted 176 pt circle, `h-24 w-24` with `mb-2`.
fn group_avatar() -> El {
    let c = palette();
    avatar(icon(Icon::UserGroup, 96.0, c.muted_foreground))
}

/// The 176 pt muted avatar circle that holds a fallback icon (`mb-2` on the icon lifts it 4 pt).
fn avatar(content: El) -> El {
    col()
        .size(crate::images::AVATAR, crate::images::AVATAR)
        .radius(radius::FULL)
        .fill(palette().muted)
        .center()
        .pb(8.0)
        .a11y_hidden()
        .child(content)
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

/// The screen's box moved or resized: its scroll padding follows the breakpoint.
fn layout_screen(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    // A layout report can arrive after this route was left (a screen switch commits first).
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
    crate::focus::refresh_on_layout(s, rect, tx);
}

/// The ready grid laid out. With live data the profiles arrive after the shell's first layout, so
/// the header chrome (or the error state's Retry) stood in for the first card; the card takes
/// over now. Focus already placed (Back-restored, a scene's seed) is left alone.
fn grid_ready(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    if s.screen != Screen::Profiles {
        return;
    }
    if let Some(first) = entry_key(s) {
        crate::focus::entry_ready(s, tx, first);
    }
    crate::focus::refresh_on_layout(s, rect, tx);
}

/// The control entering Profiles focuses: the first profile, or the first lobby when no profile
/// exists. `None` until the profiles have loaded.
pub fn entry_key(s: &State) -> Option<String> {
    let data = s.domain.profiles_ready()?;
    data.profiles()
        .first()
        .map(|profile| profile_key(&profile.id))
        .or_else(|| s.domain.lobbies.first().map(|lobby| lobby_key(&lobby.id)))
}

#[cfg(test)]
mod tests;
