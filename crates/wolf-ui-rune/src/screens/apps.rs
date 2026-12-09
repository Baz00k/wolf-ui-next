//! Profile apps library: the card grid a Moonlight session lands on. OWNER: apps agent.
//!
//! Port of `crates/wolf-ui/src/views/profiles/apps.rs`,
//! `components/profile_apps.rs` and `components/app_card.rs` without Dioxus.
//!
//! # The shell contract
//!
//! The Dioxus `AppsHeader` is the page's only top bar: Back, "Applications", the Available / A-Z
//! filter and the End session control. The body below it has no heading of its own. This screen
//! follows the same split: `shell::header` draws the title and this module contributes the filter
//! ([`filter_control`]); [`view`] draws only the grid and its loading / error / empty states.
//! That keeps "Applications" on screen once and gives the grid the whole body height.
//!
//! The body renders:
//!
//! - the loading skeleton grid, the error alert with Retry, the empty-library alert,
//! - the responsive poster grid (`images::cover` + title + status badges + pull progress),
//! - focusable cards keyed `apps/card/<app_id>` that open `Dialog::AppActions` on press.
//!
//! Sizing follows the Dioxus `CardGridViewport` rules: the column is bounded, the grid lives in
//! one vertical scroll viewport with `scroll_margin`, and every flex column between the bounded
//! root and the viewport has `min_h(0.0)` so focus reveal (Rune's `scroll_into_view` on the
//! nearest viewport) actually scrolls instead of growing the page.
//!
//! Card view models are cached per profile / filter / domain revision, so moving focus around a
//! loaded library never rebuilds or clones the app list.
//!
//! Nothing here polls or redraws while idle: all animation is Rune motion on state changes.

use std::cell::{Ref, RefCell};
use std::collections::HashMap;
use std::time::Duration;

use rune::{Cx, El, ScrollSpec, TextStyle, Tx, WakeKey, col, el, row, text};

use crate::dialogs::{self, Dialog};
use crate::domain::Loadable;
use crate::domain::apps::{AppCardData, AppFilter, AppStatusKind, AppsData};
use crate::state::{Screen, State};
use crate::theme::{bp, motion, palette, radius, space};
use crate::ui::icon::{Icon, icon};
use crate::ui::interactive::Confirm;
use crate::ui::{self, BadgeVariant, Button, ButtonSize, ButtonVariant, ProgressTone};

/// The Dioxus `APP_GRID_COLUMNS`: caps a row so the grid stays centered on ultra-wide screens.
const APP_GRID_COLUMNS: usize = 6;
/// The Dioxus `LOADING_CARD_COUNT`.
const LOADING_CARD_COUNT: usize = 8;
/// Poster aspect (`aspect-[3/4]`): width / height.
const CARD_ASPECT: f32 = 0.75;
/// Caption row height (`sm:h-9`).
const CAPTION_HEIGHT: f32 = 36.0;
/// The one scroll viewport on the screen. `page()` targets it by key.
pub const SCROLL_KEY: &str = "apps/scroll";
/// Card key prefix. Cards are `apps/card/<app_id>`.
const CARD_PREFIX: &str = "apps/card/";
/// Dioxus `CardGrid` inline max width: `22rem * 6 + 2rem * 5` at the 16 pt rem. The cap is what
/// makes the grid five 352 pt tracks wide at most (the padding leaves less than six).
const GRID_MAX_WIDTH: f32 = 352.0 * 6.0 + 32.0 * 5.0;
/// Dioxus `sm:inset-x-6 sm:top-6` for the runner/badges row and `sm:bottom-6` for the pull bar.
const POSTER_INSET: f32 = 24.0;
/// Below `sm:` the same Dioxus classes are `inset-x-4` / `top-4` / `bottom-4`.
const POSTER_INSET_BASE: f32 = 16.0;
/// Every poster draws this 2 pt frame (`border-2 border-border/70`).
const POSTER_BORDER: f32 = 2.0;

const CAPTION: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.75);
/// Badge label: Dioxus `text-sm font-semibold uppercase tracking-wider` (`text-sm` line-height 20).
const BADGE: TextStyle = TextStyle::new(14.0, 600.0).lh(20.0).tracking(0.7);
/// Coverless card title: Dioxus `text-2xl font-bold leading-tight tracking-tight`.
const FALLBACK_TITLE: TextStyle = TextStyle::new(24.0, 700.0).lh(30.0).tracking(-0.6);

/// Dioxus `ACTIVE_POLL_DELAY`: refetch while the player can see the library. Lobbies arrive live
/// on the event stream; this catches what Wolf sends no event for (images pulled or removed
/// elsewhere, apps added) and lets an "Apps unavailable" error recover on its own.
pub const ACTIVE_POLL_DELAY: Duration = Duration::from_secs(15);
/// Runtime-local key of the one apps refresh timer. Rune's toast timer is unkeyed, so any key
/// is free; a constant keeps it replaceable across frames without allocating.
const POLL_WAKE: WakeKey = WakeKey::new(0x4150_5053); // "APPS"
/// Frame-clock tolerance for "the deadline has arrived".
const DUE_EPSILON: f64 = 1e-6;

/// Screen-local state (stored on `State::apps` by `state.rs`).
#[derive(Default)]
pub struct AppsState {
    /// The active sort: availability first, or A-Z (Dioxus `AppFilter`).
    pub filter: AppFilter,
    /// The next timed refresh, on Rune's frame clock. `Some` only while the apps screen is open,
    /// so leaving it cannot leave a timer running. While nobody can see the screen it stays set
    /// with no wake armed: coming back past it means the library is stale.
    pub poll_due: Option<f64>,
    /// A timed refresh is in flight; the next tick must not stack another request.
    pub poll_in_flight: bool,
    /// View models for the loaded library, reused across focus/pointer commits.
    cards: RefCell<Option<CardCache>>,
}

/// Card view models plus the inputs they were built from.
struct CardCache {
    profile_id: String,
    filter: AppFilter,
    /// `DomainState::apps_revision` when the cache was built. Any load, lobby event or finished
    /// image pull bumps it, which is the only way the card data can change.
    revision: u64,
    cards: Vec<AppCardData>,
}

/// The apps screen body (grid or one of its load states, no heading).
pub fn view(s: &State, profile_id: &str, cx: &mut Cx<State>) -> El {
    let c = palette();
    let window_width = cx.window_size().0;
    let layout = grid_layout(window_width);
    // Dioxus `px-6 pt-6 sm:px-12 sm:pt-10`, then `section pt-4 sm:pt-6`. The shell already
    // reserves the header height above this body.
    let pad_top = if window_width >= 1280.0 {
        space::S6
    } else {
        space::S4
    };
    // Guard against a layout report arriving after this route has been left. Rune queues the
    // report for the node that laid out; a screen switch can commit first.
    let layout_profile = profile_id.to_owned();
    // Dioxus `CardGridViewport` scroll padding (`scroll-py-6 sm:scroll-py-8 md:scroll-py-10`).
    let scroll_margin = if window_width >= 1536.0 {
        space::S10
    } else if window_width >= 1280.0 {
        space::S8
    } else {
        space::S6
    };
    let body = match s.domain.apps(profile_id) {
        Some(Loadable::Ready(data)) => {
            let cards = cards_for(s, profile_id, data);
            if cards.is_empty() {
                empty_body()
            } else {
                grid_body(s, profile_id, &cards, layout)
            }
        }
        Some(Loadable::Failed(message)) => error_body(profile_id, message.clone()),
        // `None` and `Loading`/`NotLoaded` both mean "not ready yet": the Dioxus `AppsLoading`.
        _ => loading_body(layout),
    };

    col()
        .key("apps/screen")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(layout.gutter)
        .pt(pad_top)
        .fill(c.background)
        .on_layout_tx(move |s: &mut State, rect: [f32; 4], tx: &mut Tx| {
            if !matches!(&s.screen, Screen::ProfileApps { profile_id } if *profile_id == layout_profile) {
                return;
            }
            // Re-register on every layout so a resize tracks the Dioxus padding breakpoint.
            crate::focus::set_scroll_margin(s, SCROLL_KEY, scroll_margin);
            // The body's geometry changed (first layout, a new row of cards, a resize): the next
            // arrow press must resolve from this layout, not a snapshot refreshed mid-press.
            crate::focus::refresh_on_layout(s, rect, tx);
        })
        .child(body)
}

/// A load or refresh of `profile_id`'s apps landed ([`crate::domain::Outcome::AppsLoaded`]).
/// Returns whether the screen changed.
pub fn on_apps_loaded(
    s: &mut State,
    tx: &mut Tx,
    profile_id: &str,
    first: bool,
    changed: bool,
) -> bool {
    s.apps.poll_in_flight = false;
    if !changed {
        // An identical library: no focus work, no rebuild.
        return false;
    }
    if first {
        // The loading skeleton had no cards; the Dioxus grid remount autofocuses its first card
        // (or the error alert's Retry) when the load lands.
        focus_after_load(s, tx, profile_id);
    } else {
        // A focused card can vanish in a refresh; Dioxus moves focus to the first card.
        focus_after_refresh(s, tx, profile_id);
    }
    true
}

/// Entering a profile's apps screen: the Dioxus route remounts `ProfileApps`, so its sort,
/// autofocus and scroll position all start over. Do the same here, and forget the previous
/// visit's remembered card so the first card (not the last one seen) takes focus.
pub fn prepare_entry(s: &mut State) {
    s.apps.filter = AppFilter::Available;
    s.apps.poll_due = None;
    s.apps.poll_in_flight = false;
    s.apps.cards.borrow_mut().take();
    crate::focus::forget_screen(s);
}

/// The apps screen's timed refresh, chained into the app's one `poll` hook (`state::poll`).
///
/// Every 15 s while the player can see the library, and never while they can't: the apps screen
/// is where Wolf UI sits for the whole game once the player launches one, so the Dioxus app's
/// 60 s background refresh woke every idle session for nothing. "Can't see" is either signal:
///
/// - this session joined a lobby ([`crate::domain::DomainState::in_lobby`], from Wolf's event
///   stream). That is what launching a game does: Wolf streams the lobby instead and leaves Wolf
///   UI's window running unseen, without telling the window.
/// - the window is hidden or covered ([`Tx::window_visible`]).
///
/// Coming back (Rune polls once on a visibility change; the event stream asks for a poll) past
/// the deadline refreshes once, right away; before it, the timer simply resumes. The timer only
/// exists while [`Screen::ProfileApps`] is showing: leaving takes the deadline down and cancels
/// the keyed wake.
///
/// Returns whether state changed. It never returns true for a quiet library: the refresh lands
/// through [`crate::domain::apps::store_apps_result`], which drops identical data before it can
/// bump `apps_revision`.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let profile_id = match &s.screen {
        Screen::ProfileApps { profile_id } => profile_id.clone(),
        _ => {
            if s.apps.poll_due.take().is_some() {
                tx.cancel_wake(POLL_WAKE);
            }
            return false;
        }
    };
    if !tx.window_visible() || s.domain.in_lobby() {
        tx.cancel_wake(POLL_WAKE);
        return false;
    }
    match s.apps.poll_due {
        None => schedule_poll(s, clock, tx),
        Some(due) if clock + DUE_EPSILON < due => {
            // Keep the same absolute deadline alive while the screen is being drawn.
            tx.wake_at_key(POLL_WAKE, due);
        }
        Some(_) => {
            if !s.apps.poll_in_flight && crate::domain::apps::refresh_apps(s, &profile_id) {
                s.apps.poll_in_flight = true;
            }
            schedule_poll(s, clock, tx);
        }
    }
    false
}

fn schedule_poll(s: &mut State, clock: f64, tx: &mut Tx) {
    let due = clock + ACTIVE_POLL_DELAY.as_secs_f64();
    s.apps.poll_due = Some(due);
    tx.wake_at_key(POLL_WAKE, due);
}

/// Move a page of the grid, PageUp (-1) / PageDown (+1), for [`super::on_page`].
pub fn page(_s: &mut State, tx: &mut Tx, dir: i32) -> bool {
    if dir == 0 {
        return false;
    }
    // Rune pages the keyed viewport by 90% of its height, clamped, like scroll-animation.js.
    tx.scroll_page(SCROLL_KEY, dir.signum());
    true
}

/// Whether focus is in the library grid, the scope that promises the Menu "Sort" hint
/// (`data-scope-actions` on the Dioxus grid section; the filter and header have none).
pub fn sort_in_scope(s: &State) -> bool {
    s.focus
        .current()
        .is_some_and(|key| key.starts_with(CARD_PREFIX) || key == "apps/retry")
}

/// Focus the sort filter, as the Dioxus `Menu` action does: its handler runs
/// `__wolfUiFocusSelector('#apps-filter button')`, which is the *first* button (Available), not
/// the one that is currently active. Pressing Confirm there re-sorts the grid to availability
/// order, exactly like the browser. Reached through [`super::on_menu`].
pub fn focus_filter(s: &mut State, tx: &mut Tx) -> bool {
    if !matches!(s.screen, Screen::ProfileApps { .. }) {
        return false;
    }
    crate::focus::focus_key(s, tx, "apps/filter/available");
    true
}

// ---------------------------------------------------------------------------
// Layout pieces
// ---------------------------------------------------------------------------

/// The Available / A-Z segment. It lives in the shell header (Dioxus `AppsHeader`), so the
/// shell calls this; the screen body stays a pure grid.
pub fn filter_control(s: &State) -> El {
    let c = palette();
    row()
        .key("apps/filter")
        .h_fit()
        .items_center()
        .gap(space::S2)
        .radius(radius::XL)
        .border(1.0, c.border)
        .fill(c.card.alpha(0.7))
        .padding(space::S1)
        .child(filter_button(s, AppFilter::Available))
        .child(filter_button(s, AppFilter::Alphabetical))
}

fn filter_button(s: &State, item: AppFilter) -> El {
    let active = s.apps.filter == item;
    let key = match item {
        AppFilter::Available => "apps/filter/available",
        AppFilter::Alphabetical => "apps/filter/alphabetical",
    };
    Button::new(item.label())
        .key(key)
        .variant(if active {
            ButtonVariant::Default
        } else {
            ButtonVariant::Ghost
        })
        .size(ButtonSize::Sm)
        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
            s.apps.filter = item;
            // The Dioxus filter resets `selected_index` and focuses the first app afterwards.
            let profile = match &s.screen {
                Screen::ProfileApps { profile_id } => Some(profile_id.clone()),
                _ => None,
            };
            if let Some(profile) = profile {
                let first = s
                    .domain
                    .apps(&profile)
                    .and_then(Loadable::ready)
                    .and_then(|data| cards_for(s, &profile, data).first().map(card_key));
                if let Some(first) = first {
                    // Not `focus_key`: a sort is not a focus move through the old list. Its
                    // snapshot describes the previous order, and revealing from it scrolls the
                    // grid to where the new first card used to sit (the reported jump to the
                    // bottom). Focus the card, then rebuild the snapshot from the new order.
                    crate::focus::request_after_reorder(s, tx, first);
                }
            }
            // The Dioxus filter also brings the first row back into view.
            tx.scroll_to_instant(SCROLL_KEY, 0.0, 0.0);
        })
}

fn grid_body(s: &State, profile_id: &str, cards: &[AppCardData], layout: GridLayout) -> El {
    let card_els = cards
        .iter()
        .enumerate()
        .map(|(index, card)| cell(index, layout.column, app_card(s, profile_id, card, layout)))
        .collect::<Vec<_>>();
    viewport(grid(card_els, layout), layout)
}

/// The Dioxus `CardGrid` layout at one window width, in the app's 16 pt rem.
#[derive(Clone, Copy)]
struct GridLayout {
    /// One track: `minmax(18rem, 22rem)` (or `minmax(min(100%,14rem),18rem)` below `sm:`).
    column: f32,
    /// `gap-4 sm:gap-6 md:gap-8`.
    gap: f32,
    /// The screen's `px-6 sm:px-12`.
    gutter: f32,
    /// `inset-x-4 top-4 sm:inset-x-6 sm:top-6` for the runner/badges row and the pull bar.
    inset: f32,
    /// The grid's own `p-2 sm:p-4 md:p-5`.
    pad: f32,
    /// The grid's `py-6 sm:py-8 md:py-10`.
    py: f32,
    /// `min(100%, 22rem * 6 + 2rem * 5)`, the grid's border box.
    width: f32,
    /// How many tracks `auto-fill` creates: 4 at 1920, 5 at 2560.
    columns: usize,
    /// The whole track row: `columns * column + (columns - 1) * gap`. `auto-fill` keeps empty
    /// tracks, so a short last row is left-aligned with this block rather than centred.
    tracks_width: f32,
}

/// Dioxus `CardGrid` track sizing, exactly as the browser lays it out.
///
/// `tailwind.css` overrides the breakpoints to `sm: 80rem` (1280), `md: 96rem` (1536); every
/// size is a plain rem value, so the grid does NOT follow the app-wide couch scale. `auto-fill`
/// counts tracks at the track's *max* size (`22rem`), then every track takes its max and the
/// leftover is centred by `justify-center` — that is why a 1920 pt window shows four 352 pt
/// cards with a 208 pt margin, while 2560 pt shows five.
fn grid_layout(window: f32) -> GridLayout {
    let (gutter, pad, gap, py, min_w, max_w) = if window >= 1536.0 {
        // md: px-12, p-5, gap-8, py-10.
        (space::S12, space::S5, space::S8, space::S10, 288.0, 352.0)
    } else if window >= 1280.0 {
        // sm: px-12, p-4, gap-6, py-8.
        (space::S12, space::S4, space::S6, space::S8, 288.0, 352.0)
    } else {
        // base: px-6, p-2, gap-4, py-6.
        (space::S6, space::S2, space::S4, space::S6, 224.0, 288.0)
    };
    let width = (window - 2.0 * gutter).clamp(0.0, GRID_MAX_WIDTH);
    let inner = (width - 2.0 * pad).max(80.0);
    // `auto-fill` with `minmax(min, max)` repeats by the track's max size.
    let fit = ((inner + gap) / (max_w + gap)).floor().max(1.0) as usize;
    let n = fit.min(APP_GRID_COLUMNS);
    let column = ((inner - gap * (n.saturating_sub(1)) as f32) / n as f32)
        .clamp(min_w, max_w)
        .floor();
    GridLayout {
        column,
        gap,
        gutter,
        inset: if bp::sm(window) {
            POSTER_INSET
        } else {
            POSTER_INSET_BASE
        },
        pad,
        py,
        width,
        columns: n,
        tracks_width: column * n as f32 + gap * n.saturating_sub(1) as f32,
    }
}

/// One wrapped grid cell, keyed uniquely so Rune never renames siblings.
fn cell(index: usize, column: f32, card: El) -> El {
    col()
        .key(format!("apps/cell/{index}"))
        .w(column)
        .child(card)
}

/// The Dioxus `CardGrid`: a centred block of `auto-fill` tracks.
///
/// `auto-fill` keeps empty tracks, so a short last row starts at the grid's first track, not at
/// the centre of the row. Building explicit rows and centring the whole track block keeps both
/// cases identical to CSS (the same numbers as `22rem * n + 2rem * (n-1)`, centred).
fn grid(cells: Vec<El>, layout: GridLayout) -> El {
    let mut grid = col()
        .key("apps/grid")
        .w((layout.tracks_width + layout.pad * 2.0).min(layout.width))
        .self_center()
        .gap(layout.gap)
        // Dioxus `CardGrid` padding, then the AppsContent `py-6 sm:py-8 md:py-10`.
        .padding(layout.pad)
        .py(layout.py)
        // Loading skeletons and loaded cards can share the screen root's rect, so the root's
        // observer does not fire when the library lands. This grid does change size (rows of
        // real cards vs placeholder rows): refresh the focus snapshot here so the card that took
        // focus also has its label/rect available to the footer and the next arrow.
        .on_layout_tx(crate::focus::refresh_on_layout);
    for row_cells in cells.chunks(layout.columns) {
        grid = grid.child(
            row()
                .w_full()
                .justify_start()
                .gap(layout.gap)
                .children(row_cells.iter().cloned()),
        );
    }
    grid
}

/// The Dioxus `CardGridViewport`: the one scroll container, bounded by the root column.
fn viewport(grid: El, layout: GridLayout) -> El {
    col()
        .key(SCROLL_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        // Dioxus `scroll-py-6 sm:scroll-py-8 md:scroll-py-10` (same ramp as the grid's `py`).
        .scroll_margin(layout.py)
        .child(grid)
}

fn loading_body(layout: GridLayout) -> El {
    let cards = (0..LOADING_CARD_COUNT)
        .map(|index| cell(index, layout.column, app_card_skeleton(index, layout)))
        .collect::<Vec<_>>();
    viewport(grid(cards, layout), layout)
}

/// The Dioxus `AppCardSkeleton`: the real poster's aspect box and caption reservation, pulsed as
/// one surface (`animate-pulse` on the article). Its border and card fill are the Dioxus classes
/// (`border border-border bg-card/60`); inside, the full-bleed `Skeleton` is `bg-muted`, and the
/// badge/icon skeletons Dioxus layers on top are that same colour, so they stay invisible.
/// Keeping the outer box identical to [`app_poster`] + [`caption`] is what stops the grid from
/// jumping when the real cards arrive.
fn app_card_skeleton(index: usize, layout: GridLayout) -> El {
    let c = palette();
    let width = layout.column;
    let height = width / CARD_ASPECT;
    let art = (width - 2.0, height - 2.0);
    col()
        .w_full()
        .child(ui::pulse(
            el().key(format!("apps/skeleton/{index}"))
                .w_full()
                .aspect_ratio(CARD_ASPECT)
                .radius(radius::XL)
                .border(1.0, c.border)
                // Dioxus `bg-card/60`; the pulse itself comes from `animate-pulse`.
                .fill(c.card.alpha(0.6))
                .child(
                    el().key(format!("apps/skeleton/{index}/art"))
                        .absolute(1.0, 1.0)
                        .size(art.0, art.1)
                        .radius(radius::LG)
                        .fill(c.muted),
                ),
        ))
        // Reserve the caption row (`mt-4 h-8 sm:h-9`) so loaded cards don't shift.
        .child(el().mt(space::S4).h(CAPTION_HEIGHT))
}

fn error_body(profile_id: &str, message: String) -> El {
    let profile = profile_id.to_owned();
    let retry = Button::new("Retry")
        .key("apps/retry")
        // Dioxus's Retry keeps `Button`'s default `action_label`.
        .confirm(Confirm::Verb("Select"))
        .size(ButtonSize::Lg)
        .on_press(move |s: &mut State| crate::domain::load_apps(s, &profile));
    centered(ui::status_alert(
        Some("Apps unavailable".to_owned()),
        message,
        ui::StatusAlertVariant::Error,
        Some(retry),
    ))
}

fn empty_body() -> El {
    centered(ui::status_alert(
        Some("No apps found".to_owned()),
        "Add apps to this Wolf profile before launching a Moonlight session.",
        ui::StatusAlertVariant::Info,
        None,
    ))
}

fn centered(alert: El) -> El {
    col()
        .key("apps/state")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .justify_center()
        .padding(space::S6)
        .child(alert)
}

// ---------------------------------------------------------------------------
// One app card
// ---------------------------------------------------------------------------

pub(crate) fn card_key(card: &AppCardData) -> String {
    format!("{CARD_PREFIX}{}", card.id)
}

/// Card view models for one profile, built at most once per domain revision and filter.
///
/// A focus move, arrow press or pointer hover recommits this screen; without the cache every one
/// of those commits cloned the whole `App` list (with every pipeline string) and re-sorted it.
/// The cache key covers the two view inputs (profile, filter) and `DomainState::apps_revision`,
/// which the domain bumps on any load, lobby event or finished image pull.
pub(crate) fn cards_for<'a>(
    s: &'a State,
    profile_id: &str,
    data: &AppsData,
) -> Ref<'a, Vec<AppCardData>> {
    let revision = s.domain.apps_revision;
    let fresh = {
        let cache = s.apps.cards.borrow();
        cache.as_ref().is_some_and(|cache| {
            cache.profile_id == profile_id
                && cache.filter == s.apps.filter
                && cache.revision == revision
        })
    };
    if !fresh {
        // The Dioxus app marks images whose latest pull succeeded as present before sorting.
        let mut images = data.images.clone();
        s.domain.pulls.mark_pulled(&mut images);
        let cards = crate::domain::apps::sorted_apps(
            profile_id,
            data.apps.clone(),
            &data.lobbies,
            &images,
            &HashMap::new(),
            s.apps.filter,
        );
        *s.apps.cards.borrow_mut() = Some(CardCache {
            profile_id: profile_id.to_owned(),
            filter: s.apps.filter,
            revision,
            cards,
        });
    }
    Ref::map(s.apps.cards.borrow(), |cache| {
        &cache.as_ref().expect("cards were just built").cards
    })
}

/// Test seam: the cached card buffer's address, or `None` when nothing is cached for this
/// profile/filter/revision. Two views with no domain change must return the same address.
#[cfg(test)]
pub fn cached_cards_ptr(s: &State, profile_id: &str) -> Option<*const AppCardData> {
    let cache = s.apps.cards.borrow();
    cache
        .as_ref()
        .filter(|cache| {
            cache.profile_id == profile_id
                && cache.filter == s.apps.filter
                && cache.revision == s.domain.apps_revision
        })
        .map(|cache| cache.cards.as_ptr())
}

fn app_card(s: &State, profile_id: &str, card: &AppCardData, layout: GridLayout) -> El {
    let key = card_key(card);
    let focused = s.focus.current() == Some(key.as_str());

    let profile = profile_id.to_owned();
    let app_id = card.id.clone();
    let lift = crate::focus::focus_lift(s, &key);
    let ring_key = key.clone();
    // The ring belongs to the poster, not to the trigger + caption: the poster draws it for this
    // key so the caption stays outside the outline, exactly like Dioxus.
    // Dioxus `AppCard`: `action_label: "Actions"`.
    ui::interactive::interactive(
        ui::interactive::Control::new(
            key,
            format!("Actions for {}", card.title),
            ui::interactive::Look::Bare,
            ui::interactive::Ring::Child,
        )
        .confirm(ui::interactive::Confirm::Verb("Actions")),
        move |s: &mut State, tx: &mut Tx| {
            dialogs::open(s, tx, Dialog::app_actions(profile.clone(), app_id.clone()));
        },
    )
    .motion(motion::LIFT)
    .w_full()
    // Dioxus `focus-visible:-top-1 active:top-0.5`: the trigger slides, it does not scale.
    .offset(0.0, lift)
    .press_offset(0.0, 2.0)
    .child(
        col()
            .w_full()
            .child(app_poster(s, card, layout, focused, &ring_key))
            .child(caption(card, focused)),
    )
}

fn app_poster(s: &State, card: &AppCardData, layout: GridLayout, focused: bool, key: &str) -> El {
    let c = palette();
    let width = layout.column;
    let height = width / CARD_ASPECT;
    // CSS `border-box`: the 2 pt frame eats into the aspect box, the artwork fills what is left.
    let art = (width - POSTER_BORDER * 2.0, height - POSTER_BORDER * 2.0);
    let unavailable = card.status.kind == AppStatusKind::MissingImage;
    let playing = card.status.kind == AppStatusKind::Playing;

    let artwork = match card.source.icon_png_path.as_deref() {
        Some(path) if !path.trim().is_empty() => {
            if unavailable {
                // Dioxus `grayscale brightness-40` on the missing image.
                crate::images::cover_unavailable(s, Some(path), art, &card.title)
            } else {
                crate::images::cover(s, Some(path), art, &card.title)
            }
        }
        // `HiCube` + the title, centred inside the card (`title` wraps under the icon).
        _ => fallback_art(card, focused, art),
    }
    .absolute(0.0, 0.0);

    let pull = crate::domain::apps::docker_image(&card.source).and_then(|image| {
        let kind = s.domain.pulls.kind(image)?;
        Some((kind, s.domain.pulls.progress(image)))
    });

    // Badges, top right (`absolute inset-x-4 top-4 … sm:inset-x-6 sm:top-6`).
    let mut badges = col().items_end().gap(space::S2);
    if card.supports_hdr {
        badges = badges.child(card_badge(
            BadgeVariant::Warning,
            "HDR",
            space::S2,
            space::S1,
            None,
        ));
    }
    if let Some((kind, progress)) = pull {
        badges = badges.child(card_badge(
            BadgeVariant::Warning,
            format!("{} {progress}%", kind.progress_label()),
            space::S3,
            space::S1_5,
            Some(c.warning_text),
        ));
    } else if unavailable {
        badges = badges.child(card_badge(
            BadgeVariant::Overlay,
            "Not installed",
            space::S3,
            space::S1_5,
            None,
        ));
    }
    if playing {
        badges = badges.child(card_badge(
            BadgeVariant::Overlay,
            "Playing",
            space::S3,
            space::S1_5,
            Some(c.success),
        ));
    }

    // Absolute children measure from the border box, while CSS positions them from the padding
    // box: `inset-x-6 top-6` is 24 pt inside the 2 pt border.
    let inset = POSTER_BORDER + layout.inset;
    let show_runner = card.runner != "Docker";
    let top = row()
        .absolute(inset, inset)
        .w(width - POSTER_BORDER * 2.0 - layout.inset * 2.0)
        .items_start()
        .justify_between()
        .gap(space::S3)
        .child(if show_runner {
            text(card.runner.clone())
                .font(BADGE)
                .text_case(rune::TextCase::Uppercase)
                .color(c.muted_foreground)
                .truncate()
        } else {
            el()
        })
        .child(badges);

    let mut poster = col()
        .key("apps/poster")
        .w_full()
        .aspect_ratio(CARD_ASPECT)
        .radius(radius::XL)
        // Dioxus `border-border/70`: the token's 15 % white at 70 % opacity (not 70 % white).
        .border(POSTER_BORDER, c.border.alpha(c.border.a * 0.7))
        .fill(c.card)
        // Dioxus `group-focus-visible:outline-3 outline-offset-4 outline-foreground` on the Card.
        .focus_ring_for(key, 3.0, 4.0, c.ring)
        .focus_ring_radius(radius::XL + 4.0 + 3.0)
        // The artwork clips to `rounded-lg`; the focus ring is painted by this element, so the
        // clip lives on the art wrapper (a clip here would cut the ring).
        .child(
            el().key("apps/art")
                // Absolute children measure from the border box; the artwork sits inside the
                // 2 pt frame like the border-box layout in CSS.
                .absolute(POSTER_BORDER, POSTER_BORDER)
                .size(art.0, art.1)
                .radius(radius::LG)
                .clip_rounded(radius::LG)
                .child(artwork),
        )
        .child(top);

    if let Some((_, value)) = pull {
        // Dioxus `PullProgressBar`: `absolute inset-x-4 bottom-4 sm:inset-x-6 sm:bottom-6 h-2
        // bg-black/60` — an 8 pt bar on the dark veil, not the 6 pt `bg-background/80` default.
        poster = poster.child(
            ui::progress(value, ProgressTone::Warning)
                .key("apps/progress")
                .absolute(inset, height - POSTER_BORDER - layout.inset - 8.0)
                .w(width - POSTER_BORDER * 2.0 - layout.inset * 2.0)
                .h(8.0)
                .fill(c.track_over_art),
        );
    }

    // Dioxus `opacity-80` on the card, `opacity-100` while focused.
    poster.dim(if focused { 1.0 } else { 0.8 })
}

/// The Dioxus coverless card: a `HiCube` glyph over the title, both centred in the poster.
fn fallback_art(card: &AppCardData, focused: bool, art: (f32, f32)) -> El {
    let c = palette();
    el().size(art.0, art.1).center().child(
        col()
            .items_center()
            .gap(space::S4)
            .px(space::S6)
            // Dioxus keeps the glyph `text-muted-foreground` even while the card is focused.
            .child(icon(Icon::Cube, 96.0, c.muted_foreground))
            .child(
                text(card.title.clone())
                    .font(FALLBACK_TITLE)
                    // Dioxus inherits the card text colour: muted, `card-foreground` on focus.
                    .color(if focused {
                        c.card_foreground
                    } else {
                        c.muted_foreground
                    })
                    .align(rune::Align::Center)
                    .wrap(),
            ),
    )
}

/// A Dioxus `Badge`: Dioxus `rounded-full border px-3 py-1 text-sm font-semibold uppercase
/// tracking-wider`, variant colours, and the `StatusBadge`/`PullBadge` overrides (px/py, dot).
fn card_badge(
    variant: BadgeVariant,
    label: impl Into<String>,
    px: f32,
    py: f32,
    dot: Option<rune::Color>,
) -> El {
    let c = palette();
    // `PullBadge` is `Badge Warning` with `bg-black/55`: the warning border/ink over the dark veil.
    // `HDR` (also Warning, no dot) keeps the amber tint.
    let pull_warning = variant == BadgeVariant::Warning && dot.is_some();
    let (mut fill, border, ink) = match variant {
        BadgeVariant::Neutral => (rune::Color::TRANSPARENT, c.border, c.muted_foreground),
        BadgeVariant::Success => (c.success_soft, c.success.alpha(0.3), c.success_text),
        BadgeVariant::Warning => (c.warning_soft, c.warning.alpha(0.3), c.warning_text),
        // StatusBadge: `bg-black/55`, transparent border.
        BadgeVariant::Overlay => (
            c.overlay_badge,
            rune::Color::TRANSPARENT,
            c.muted_foreground,
        ),
    };
    if pull_warning {
        fill = c.overlay_badge;
    }
    let mut pill = row()
        .h_fit()
        .items_center()
        .gap(space::S2)
        .px(px)
        .py(py)
        .radius(radius::FULL)
        .fill(fill)
        .a11y_hidden();
    if border.a > 0.0 {
        pill = pill.border(1.0, border);
    }
    if let Some(dot) = dot {
        pill = pill.child(el().size(8.0, 8.0).radius(radius::FULL).fill(dot));
    }
    pill.child(
        text(label)
            .font(BADGE)
            .text_case(rune::TextCase::Uppercase)
            .color(ink)
            .truncate(),
    )
}

fn caption(card: &AppCardData, focused: bool) -> El {
    let c = palette();
    col()
        .w_full()
        .mt(space::S4)
        .h(CAPTION_HEIGHT)
        .justify_center()
        .px(space::S2)
        .child(
            text(card.title.clone())
                .w_full()
                .truncate()
                .font(CAPTION)
                .color(c.card_foreground)
                // Dioxus `opacity-0 group-focus-visible:opacity-100`: only the focused card's
                // caption is shown, but its row is always reserved so the grid never shifts.
                .opacity(if focused { 1.0 } else { 0.0 })
                .opacity_motion(motion::STATE),
        )
}

// ---------------------------------------------------------------------------
// Entry focus
// ---------------------------------------------------------------------------

/// The control entering a profile's library focuses: its first card, or the error state's Retry.
/// `None` while the library loads or when it is empty (the first candidate stands in).
pub fn entry_key(s: &State, profile_id: &str) -> Option<String> {
    match s.domain.apps(profile_id)? {
        Loadable::Ready(data) => cards_for(s, profile_id, data).first().map(card_key),
        Loadable::Failed(_) => Some("apps/retry".to_owned()),
        _ => None,
    }
}

/// A load (first visit or Retry) finished: the Dioxus grid remounts and its `autofocus` card
/// takes focus, or the error alert's Retry button does. The loading skeleton had no cards, so
/// this deliberately moves focus even if the user parked it in the header meanwhile.
pub fn focus_after_load(s: &mut State, tx: &mut Tx, profile_id: &str) {
    let Screen::ProfileApps { profile_id: shown } = &s.screen else {
        return;
    };
    if shown != profile_id {
        // The response arrived after the user moved to another profile's library.
        return;
    }
    let profile_id = profile_id.to_owned();
    // `Some(Some(card))`, `Some(None)` (ready but empty), or `None` (nothing to focus yet).
    let target = match s.domain.apps(&profile_id) {
        Some(Loadable::Ready(data)) => Some(cards_for(s, &profile_id, data).first().map(card_key)),
        Some(Loadable::Failed(_)) => Some(Some("apps/retry".to_owned())),
        _ => None,
    };
    match target {
        // The cards mount in this change's commit, after this update: keep the ask until they do.
        Some(Some(key)) => {
            crate::focus::entry_placed(s);
            crate::focus::request_when_shown(s, tx, key);
        }
        Some(None) => crate::focus::refocus_screen(s, tx),
        None => {}
    }
}

/// A refresh changed the library. If the focused card (or the error state's Retry) disappeared,
/// Dioxus's focus MutationObserver focuses the first candidate again; do the same. Focus that is
/// already on a surviving card, or in the header/filter, is left alone.
pub fn focus_after_refresh(s: &mut State, tx: &mut Tx, profile_id: &str) {
    let Screen::ProfileApps { profile_id: shown } = &s.screen else {
        return;
    };
    if shown != profile_id {
        return;
    }
    let profile_id = profile_id.to_owned();
    let Some(current) = s
        .focus
        .current()
        .map(str::to_owned)
        .or_else(|| tx.focused().map(str::to_owned))
    else {
        // Nothing focused (the previous body had nothing focusable): take the new default.
        focus_after_load(s, tx, &profile_id);
        return;
    };
    let was_body_control = current.starts_with(CARD_PREFIX) || current == "apps/retry";
    if !was_body_control {
        return;
    }

    let mut lost = false;
    let mut target = None;
    match s.domain.apps(&profile_id) {
        Some(Loadable::Ready(data)) => {
            let cards = cards_for(s, &profile_id, data);
            if !cards.iter().any(|card| card_key(card) == current) {
                lost = true;
                target = cards.first().map(card_key);
            }
        }
        Some(Loadable::Failed(_)) => {
            if current != "apps/retry" {
                lost = true;
                target = Some("apps/retry".to_owned());
            }
        }
        _ => lost = true,
    }
    if !lost {
        return;
    }
    match target {
        Some(key) => crate::focus::request_when_shown(s, tx, key),
        None => crate::focus::refocus_screen(s, tx),
    }
}

#[cfg(test)]
mod tests;
