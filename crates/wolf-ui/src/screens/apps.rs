//! Profile apps library: the poster grid a Moonlight session lands on.
//!
//! The shell header is the page's only top bar (Back, "Applications", the Available / A-Z filter,
//! End session). This module contributes the filter ([`filter_control`]); [`view`] draws only the
//! grid and its loading / error / empty states, so "Applications" appears once and the grid gets
//! the whole body height.
//!
//! Cards are keyed `apps/card/<app_id>` and open the app-actions dialog on press. Every flex
//! column between the bounded root and the scroll viewport gets `min_h(0.0)`, or Rune's focus
//! reveal grows the page instead of scrolling it. Card view models are cached per profile, filter
//! and domain revision, so moving focus never rebuilds the app list.

use std::cell::{Ref, RefCell};
use std::time::Duration;

use rune::{Cx, El, ScrollSpec, Tx, WakeKey, col, el, row, text};

use crate::dialogs::{self, Dialog};
use crate::domain::Loadable;
use crate::domain::apps::{AppCardData, AppFilter, AppStatusKind, AppsData};
use crate::state::{Screen, State};
use crate::theme::{bp, motion, palette, radius, space, type_};
use crate::ui::badge::{Mark, badge};
use crate::ui::card_grid::CardGrid;
use crate::ui::icon::{Icon, icon};
use crate::ui::interactive::Confirm;
use crate::ui::{self, BadgeVariant, Button, ButtonSize, ButtonVariant, ProgressTone};

/// Caps a row so the grid stays centered on ultra-wide screens.
const APP_GRID_COLUMNS: usize = 6;
const LOADING_CARD_COUNT: usize = 8;
/// Poster aspect: width / height.
const CARD_ASPECT: f32 = 0.75;
/// Caption row height, in pt.
const CAPTION_HEIGHT: f32 = 36.0;
/// The one scroll viewport on the screen. `page()` targets it by key.
pub const SCROLL_KEY: &str = "apps/scroll";
/// Card key prefix. Cards are `apps/card/<app_id>`.
const CARD_PREFIX: &str = "apps/card/";
/// The grid's max width: six 352 pt tracks and five 32 pt gaps. The cap is what makes the grid
/// five tracks wide at most (the padding leaves less than six).
const GRID_MAX_WIDTH: f32 = 352.0 * 6.0 + 32.0 * 5.0;
/// Inset of the runner/badges row and the pull bar from the poster frame, above `sm`.
const POSTER_INSET: f32 = 24.0;
/// The same inset below `sm`.
const POSTER_INSET_BASE: f32 = 16.0;
/// The poster's frame width, in pt.
const POSTER_BORDER: f32 = 2.0;
/// Padding (x, y) of the poster's status and pull pills, in pt.
const STATUS_BADGE: (f32, f32) = (space::S3, space::S1_5);

/// Refetch interval while the player can see the library. Lobbies arrive live on the event
/// stream; this catches what Wolf sends no event for (images pulled or removed elsewhere, apps
/// added) and lets an "Apps unavailable" error recover on its own.
pub const ACTIVE_POLL_DELAY: Duration = Duration::from_secs(15);
/// Wake key of the one apps refresh timer. Any key is free (Rune's toast timer is unkeyed); a
/// constant keeps the timer replaceable across frames without allocating.
const POLL_WAKE: WakeKey = WakeKey::new(0x4150_5053); // "APPS"
/// Frame-clock tolerance for "the deadline has arrived".
const DUE_EPSILON: f64 = 1e-6;

/// Screen-local state (stored on `State::apps` by `state.rs`).
#[derive(Default)]
pub struct AppsState {
    /// The active sort: availability first, or A-Z.
    pub filter: AppFilter,
    /// The next timed refresh, on Rune's frame clock. `Some` only while the apps screen is open,
    /// so leaving it cannot leave a timer running. While nobody can see the screen it stays set
    /// with no wake armed: coming back past it means the library is stale.
    pub poll_due: Option<f64>,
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
    // Top padding; the shell already reserves the header height above this body.
    let pad_top = if window_width >= 1280.0 {
        space::S6
    } else {
        space::S4
    };
    // Guard against a layout report arriving after this route has been left. Rune queues the
    // report for the node that laid out; a screen switch can commit first.
    let layout_profile = profile_id.to_owned();
    // Viewport scroll padding, so focus reveal leaves a margin.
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
        // `None` and `Loading`/`NotLoaded` both mean "not ready yet".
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
            // Re-register on every layout so a resize tracks the padding breakpoint.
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
    if !changed {
        return false;
    }
    if first {
        // The loading skeleton had no cards; the first card (or the error alert's Retry) takes
        // focus when the load lands.
        focus_after_load(s, tx, profile_id);
    } else {
        focus_after_refresh(s, tx, profile_id);
    }
    true
}

/// Entering a profile's apps screen: sort, focus and scroll position all start over, and the
/// previous visit's remembered card is forgotten so the first card (not the last one seen) takes
/// focus.
pub fn prepare_entry(s: &mut State) {
    s.apps.filter = AppFilter::Available;
    s.apps.poll_due = None;
    s.apps.cards.borrow_mut().take();
    crate::focus::forget_screen(s);
}

/// The apps screen's timed refresh, chained into the app's one `poll` hook (`state::poll`).
///
/// Runs every 15 s only while the player can see the library: launching a game makes Wolf stream
/// a lobby and leaves Wolf UI's window running unseen
/// ([`crate::domain::DomainState::in_lobby`], from the event stream), and a hidden or covered
/// window ([`Tx::window_visible`]) counts too. A refresh there would wake every idle session for
/// nothing.
///
/// Coming back past the deadline (Rune polls once on a visibility change; the event stream asks
/// for a poll) refreshes once, right away; before it, the timer just resumes. The timer only
/// exists while [`Screen::ProfileApps`] shows: leaving drops the deadline and cancels the wake.
///
/// Returns whether state changed; a quiet library never does, because identical data is dropped
/// before it can bump `apps_revision` ([`crate::domain::apps::store_apps_result`]).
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
            // Never stacks: a load or refresh of this library already out is the refresh.
            crate::domain::apps::refresh_apps(s, &profile_id);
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
    // Rune pages the keyed viewport by 90 % of its height, clamped.
    tx.scroll_page(SCROLL_KEY, dir.signum());
    true
}

/// Whether focus is in the library grid, the scope that promises the Menu "Sort" hint (the
/// filter and header have none).
pub fn sort_in_scope(s: &State) -> bool {
    s.focus
        .current()
        .is_some_and(|key| key.starts_with(CARD_PREFIX) || key == "apps/retry")
}

/// Focus the sort filter: the *first* button (Available), not the one that is currently active.
/// Pressing Confirm there re-sorts the grid to availability order. Reached through
/// [`super::on_menu`].
pub fn focus_filter(s: &mut State, tx: &mut Tx) -> bool {
    if !matches!(s.screen, Screen::ProfileApps { .. }) {
        return false;
    }
    crate::focus::focus_key(s, tx, "apps/filter/available");
    true
}

/// The Available / A-Z segment. It lives in the shell header, so the shell calls this; the
/// screen body stays a pure grid.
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
                    // grid to where the new first card used to sit (the jump to the bottom).
                    // Focus the card, then rebuild the snapshot from the new order.
                    crate::focus::request_after_reorder(s, tx, first);
                }
            }
            // The new order starts at the top, not where the old one was scrolled to.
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

/// The grid layout at one window width, in pt.
#[derive(Clone, Copy)]
struct GridLayout {
    /// One track's width.
    column: f32,
    gap: f32,
    /// The screen's horizontal padding.
    gutter: f32,
    /// The runner/badges row's and pull bar's inset from the poster frame.
    inset: f32,
    /// The grid's own padding.
    pad: f32,
    /// The grid's vertical padding.
    py: f32,
    /// The grid's border-box width, capped at [`GRID_MAX_WIDTH`].
    width: f32,
    /// How many tracks `auto-fill` creates at this width: 4 at 1920, 5 at 2560.
    columns: usize,
    /// The whole track row: `columns * column + (columns - 1) * gap`. Empty `auto-fill` tracks
    /// are kept, so a short last row stays left-aligned with this block rather than centred.
    tracks_width: f32,
}

/// Grid track sizing.
///
/// The breakpoints are 1280 and 1536 pt, and every size is a plain 16 pt rem rather than the
/// app-wide couch scale. `auto-fill` counts tracks at the track's max (352 pt), so a 1920 pt
/// window shows four cards and a 2560 pt one shows five, with the leftover centred.
fn grid_layout(window: f32) -> GridLayout {
    let grid = CardGrid::at(window);
    let (gutter, py) = if bp::md(window) {
        (space::S12, space::S10)
    } else if bp::sm(window) {
        (space::S12, space::S8)
    } else {
        (space::S6, space::S6)
    };
    let width = (window - 2.0 * gutter).clamp(0.0, GRID_MAX_WIDTH);
    let inner = width - 2.0 * grid.pad;
    // `auto-fill` keeps every track it creates, so the columns are the full capacity.
    let columns = grid.capacity(inner, APP_GRID_COLUMNS);
    let column = grid.track_width(inner, columns);
    GridLayout {
        column,
        gap: grid.gap,
        gutter,
        inset: if bp::sm(window) {
            POSTER_INSET
        } else {
            POSTER_INSET_BASE
        },
        pad: grid.pad,
        py,
        width,
        columns,
        tracks_width: grid.span(column, columns),
    }
}

/// One wrapped grid cell, keyed uniquely so Rune never renames siblings.
fn cell(index: usize, column: f32, card: El) -> El {
    col()
        .key(format!("apps/cell/{index}"))
        .w(column)
        .child(card)
}

/// A centred block of tracks.
///
/// `auto-fill` keeps empty tracks, so a short last row would start at the grid's first track
/// rather than follow the centred block. Building explicit rows and centring the block keeps a
/// short row aligned with a full one.
fn grid(cells: Vec<El>, layout: GridLayout) -> El {
    let mut grid = col()
        .key("apps/grid")
        .w((layout.tracks_width + layout.pad * 2.0).min(layout.width))
        .self_center()
        .gap(layout.gap)
        // The grid padding, then the content's vertical padding.
        .padding(layout.pad)
        .py(layout.py)
        // The screen root's rect doesn't change when skeletons become cards, so its observer
        // doesn't fire. This grid does change size, so refresh the focus snapshot here, or the
        // card that took focus has no rect for the footer and the next arrow.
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

/// The one scroll container, bounded by the root column.
fn viewport(grid: El, layout: GridLayout) -> El {
    col()
        .key(SCROLL_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        // Keep focus reveal clear of the viewport edge, matching the grid's vertical padding.
        .scroll_margin(layout.py)
        .child(grid)
}

fn loading_body(layout: GridLayout) -> El {
    let cards = (0..LOADING_CARD_COUNT)
        .map(|index| cell(index, layout.column, app_card_skeleton(index, layout)))
        .collect::<Vec<_>>();
    viewport(grid(cards, layout), layout)
}

/// The skeleton card: the real poster's aspect box and caption reservation, pulsed as one
/// surface. Its box must match [`app_poster`] + [`caption`] exactly, or the grid jumps when the
/// real cards arrive.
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
                .fill(c.card.alpha(0.6))
                .child(
                    el().key(format!("apps/skeleton/{index}/art"))
                        .absolute(1.0, 1.0)
                        .size(art.0, art.1)
                        .radius(radius::LG)
                        .fill(c.muted),
                ),
        ))
        // Reserve the caption row so loaded cards don't shift.
        .child(el().mt(space::S4).h(CAPTION_HEIGHT))
}

fn error_body(profile_id: &str, message: String) -> El {
    let profile = profile_id.to_owned();
    let retry = Button::new("Retry")
        .key("apps/retry")
        // Retry keeps `Button`'s default `action_label`.
        .confirm(Confirm::Verb("Select"))
        .size(ButtonSize::Lg)
        .on_press(move |s: &mut State| {
            crate::domain::load_apps(s, &profile);
        });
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
        // Mark images whose latest pull succeeded as present before sorting.
        let mut images = data.images.clone();
        s.domain.pulls.mark_pulled(&mut images);
        let cards = crate::domain::apps::sorted_apps(
            profile_id,
            data.apps.clone(),
            &data.lobbies,
            &images,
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
    // key so the caption stays outside the outline.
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
    // The trigger slides on focus and press, it does not scale.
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
    // The frame eats into the aspect box; the artwork fills what is left.
    let art = (width - POSTER_BORDER * 2.0, height - POSTER_BORDER * 2.0);
    let unavailable = card.status.kind == AppStatusKind::MissingImage;
    let playing = card.status.kind == AppStatusKind::Playing;

    let artwork = match card.source.icon_png_path.as_deref() {
        Some(path) if !path.trim().is_empty() => {
            if unavailable {
                crate::images::cover_unavailable(s, Some(path), art, &card.title)
            } else {
                crate::images::cover(s, Some(path), art, &card.title)
            }
        }
        _ => fallback_art(card, focused, art),
    }
    .absolute(0.0, 0.0);

    let pull = crate::domain::apps::docker_image(&card.source).and_then(|image| {
        let kind = s.domain.pulls.kind(image)?;
        Some((kind, s.domain.pulls.progress(image)))
    });

    let mut badges = col().items_end().gap(space::S2);
    if card.supports_hdr {
        badges = badges.child(badge(
            BadgeVariant::Warning,
            None,
            "HDR",
            (space::S2, space::S1),
        ));
    }
    if let Some((kind, progress)) = pull {
        badges = badges.child(badge(
            BadgeVariant::WarningOverlay,
            Some(Mark::Dot(c.warning_text)),
            format!("{} {progress}%", kind.progress_label()),
            STATUS_BADGE,
        ));
    } else if unavailable {
        badges = badges.child(badge(
            BadgeVariant::Overlay,
            None,
            "Not installed",
            STATUS_BADGE,
        ));
    }
    if playing {
        badges = badges.child(badge(
            BadgeVariant::Overlay,
            Some(Mark::Dot(c.success)),
            "Playing",
            STATUS_BADGE,
        ));
    }

    // Rune measures absolute children from the border box; the poster insets are measured from
    // inside the frame.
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
                .font(type_::BADGE)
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
        // 70 % of the border token's own alpha, not 70 % white.
        .border(POSTER_BORDER, c.border.alpha(c.border.a * 0.7))
        .fill(c.card)
        .focus_ring_for(key, 3.0, 4.0, c.ring)
        .focus_ring_radius(radius::XL + 4.0 + 3.0)
        // The focus ring is painted by this element, so the clip lives on the art wrapper; a clip
        // here would cut the ring.
        .child(
            el().key("apps/art")
                .absolute(POSTER_BORDER, POSTER_BORDER)
                .size(art.0, art.1)
                .radius(radius::LG)
                .clip_rounded(radius::LG)
                .child(artwork),
        )
        .child(top);

    if let Some((_, value)) = pull {
        // The pull bar is 8 pt tall and sits on the dark veil over the cover.
        poster = poster.child(
            ui::progress(value, ProgressTone::Warning)
                .key("apps/progress")
                .absolute(inset, height - POSTER_BORDER - layout.inset - 8.0)
                .w(width - POSTER_BORDER * 2.0 - layout.inset * 2.0)
                .h(8.0)
                .fill(c.track_over_art),
        );
    }

    poster.dim(if focused { 1.0 } else { 0.8 })
}

/// The coverless card: a cube glyph over the title, both centred in the poster.
fn fallback_art(card: &AppCardData, focused: bool, art: (f32, f32)) -> El {
    let c = palette();
    el().size(art.0, art.1).center().child(
        col()
            .items_center()
            .gap(space::S4)
            .px(space::S6)
            // The glyph stays muted even while the card is focused.
            .child(icon(Icon::Cube, 96.0, c.muted_foreground))
            .child(
                text(card.title.clone())
                    .font(type_::APP_CARD_TITLE)
                    // The title follows the card's text colour.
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
                .font(type_::APP_CARD_LABEL_SM)
                .color(c.card_foreground)
                // Only the focused card's caption is visible; its row is always reserved so the
                // grid never shifts.
                .opacity(if focused { 1.0 } else { 0.0 })
                .opacity_motion(motion::STATE),
        )
}

/// The control entering a profile's library focuses: its first card, or the error state's Retry.
/// `None` while the library loads or when it is empty (the first candidate stands in).
pub fn entry_key(s: &State, profile_id: &str) -> Option<String> {
    match s.domain.apps(profile_id)? {
        Loadable::Ready(data) => cards_for(s, profile_id, data).first().map(card_key),
        Loadable::Failed(_) => Some("apps/retry".to_owned()),
        _ => None,
    }
}

/// A load (first visit or Retry) finished: the first card takes focus, or the error alert's Retry
/// button does. The loading skeleton had no cards, so this deliberately moves focus even if the
/// user parked it in the header meanwhile, but never from inside an open dialog (it returns
/// focus to its opener when it closes).
pub fn focus_after_load(s: &mut State, tx: &mut Tx, profile_id: &str) {
    if s.dialogs.open.is_some() {
        return;
    }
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
/// focus the first candidate again. Focus that is already on a surviving card, or in the
/// header/filter, is left alone, and so is focus in an open dialog (closing it falls back from
/// a card that is gone, [`crate::focus::returned_to`]).
pub fn focus_after_refresh(s: &mut State, tx: &mut Tx, profile_id: &str) {
    if s.dialogs.open.is_some() {
        return;
    }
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
