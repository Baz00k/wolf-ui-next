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

use rune::{Cx, El, ScrollSpec, TextStyle, Tx, col, el, row, text};

use crate::dialogs::{self, Dialog};
use crate::domain::Loadable;
use crate::domain::apps::{AppCardData, AppFilter, AppStatusKind, AppsData};
use crate::state::{Screen, State};
use crate::theme::{self, motion, palette, radius, space, type_};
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

const CAPTION: TextStyle = TextStyle::new(30.0, 700.0).lh(36.0).tracking(-0.75);

/// Screen-local state (stored on `State::apps` by `state.rs`).
#[derive(Default)]
pub struct AppsState {
    /// The active sort: availability first, or A-Z (Dioxus `AppFilter`).
    pub filter: AppFilter,
    /// Whether the first laid-out frame has placed focus (first card / seeded card / shell).
    pub booted: bool,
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
    let scale = theme::scale(cx);
    let window_width = cx.window_size().0;
    let (column, gap, gutter, grid_pad) = grid_layout(window_width);
    let poster = (column, column / CARD_ASPECT);
    let grid_pad_y = space::S10 * scale;
    // Dioxus `px-6 pt-6 sm:px-12 sm:pt-10`, then `section pt-4 sm:pt-6`. The shell already
    // reserves the header height above this body.
    let pad_top = if window_width >= 1280.0 {
        space::S6 * scale
    } else {
        space::S4 * scale
    };

    let mut boot_target = String::new();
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
            if let Some(first) = cards.first() {
                boot_target = card_key(first);
            }
            if cards.is_empty() {
                empty_body()
            } else {
                grid_body(
                    s, cx, profile_id, &cards, column, poster, gap, grid_pad, grid_pad_y,
                )
            }
        }
        Some(Loadable::Failed(message)) => {
            boot_target = "apps/retry".to_owned();
            error_body(profile_id, message.clone())
        }
        // `None` and `Loading`/`NotLoaded` both mean "not ready yet": the Dioxus `AppsLoading`.
        _ => loading_body(column, poster, gap, grid_pad, grid_pad_y),
    };

    col()
        .key("apps/screen")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .px(gutter)
        .pt(pad_top)
        .fill(c.background)
        .on_layout_tx(move |s, _rect, tx| {
            // Re-register on every layout so a resize tracks the Dioxus padding breakpoint.
            crate::focus::set_scroll_margin(s, SCROLL_KEY, scroll_margin);
            boot(s, tx, &boot_target)
        })
        .on_any_press(crate::focus::refresh_on_press)
        .child(body)
}

/// Move a page of the grid, PageUp (-1) / PageDown (+1). The one-line hook lives in
/// `input::dispatch` (see the module report): `Action::PageDown => apps::page(s, tx, 1)`.
pub fn page(_s: &mut State, tx: &mut Tx, dir: i32) -> bool {
    if dir == 0 {
        return false;
    }
    // Rune pages the keyed viewport by 90% of its height, clamped, like scroll-animation.js.
    tx.scroll_page(SCROLL_KEY, dir.signum());
    true
}

/// Focus the sort filter, as the Dioxus `Menu` action does. Hook in `input::dispatch`:
/// `Action::Menu => apps::focus_filter(s, tx)`.
pub fn focus_filter(s: &mut State, tx: &mut Tx) -> bool {
    if !matches!(s.screen, Screen::ProfileApps { .. }) {
        return false;
    }
    let key = match s.apps.filter {
        AppFilter::Available => "apps/filter/available",
        AppFilter::Alphabetical => "apps/filter/alphabetical",
    };
    crate::focus::focus_key(s, tx, key);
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
                    crate::focus::focus_key(s, tx, first);
                }
            }
            // The Dioxus filter also brings the first row back into view.
            tx.scroll_to_instant(SCROLL_KEY, 0.0, 0.0);
        })
}

fn grid_body(
    s: &State,
    cx: &mut Cx<State>,
    profile_id: &str,
    cards: &[AppCardData],
    column: f32,
    poster: (f32, f32),
    gap: f32,
    pad: f32,
    py: f32,
) -> El {
    let cover_cx: &Cx<State> = cx;
    let card_els = cards
        .iter()
        .enumerate()
        .map(|(index, card)| {
            cell(
                index,
                column,
                app_card(s, cover_cx, profile_id, card, poster),
            )
        })
        .collect::<Vec<_>>();
    viewport(grid(card_els, gap, pad, py))
}

/// Dioxus `CardGrid` track sizing, fitted to the width the screen gutter actually leaves.
///
/// `theme::card_width` takes the real content width; this screen has `sm:px-12` around the grid
/// and the grid has its own `CardGrid` padding, so both are subtracted first. Same breakpoints
/// and `minmax(18rem, 22rem)` / `minmax(min(100%,14rem), 18rem)` bounds.
fn grid_layout(window: f32) -> (f32, f32, f32, f32) {
    let scale = theme::scale_for_width(window);
    let (gutter, pad, gap) = if window >= 1280.0 * scale {
        (space::S12 * scale, space::S5, space::S8)
    } else {
        (space::S6 * scale, space::S2, space::S4)
    };
    let content = (window - 2.0 * gutter - 2.0 * pad).max(120.0);
    let column = theme::card_width(window, content, APP_GRID_COLUMNS);
    (column, gap, gutter, pad)
}

/// One wrapped grid cell, keyed uniquely so Rune never renames siblings.
fn cell(index: usize, column: f32, card: El) -> El {
    col()
        .key(format!("apps/cell/{index}"))
        .w(column)
        .child(card)
}

/// The Dioxus `CardGrid`: centered, wrapping tracks capped at [`APP_GRID_COLUMNS`].
fn grid(cells: impl IntoIterator<Item = El>, gap: f32, pad: f32, py: f32) -> El {
    row()
        .key("apps/grid")
        .w_full()
        .max_w(352.0 * APP_GRID_COLUMNS as f32 + 32.0 * (APP_GRID_COLUMNS - 1) as f32)
        .self_center()
        .flex_wrap()
        .justify_center()
        .gap(gap)
        // Dioxus `CardGrid` padding, then the AppsContent `py-6 sm:py-8 md:py-10`.
        .padding(pad)
        .py(py)
        .children(cells)
}

/// The Dioxus `CardGridViewport`: the one scroll container, bounded by the root column.
fn viewport(grid: El) -> El {
    col()
        .key(SCROLL_KEY)
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        // Dioxus `scroll-py-6 sm:scroll-py-8 md:scroll-py-10`.
        .scroll_margin(space::S6)
        .child(grid)
}

fn loading_body(column: f32, poster: (f32, f32), gap: f32, pad: f32, py: f32) -> El {
    let cards = (0..LOADING_CARD_COUNT)
        .map(|index| {
            cell(
                index,
                column,
                col()
                    .w_full()
                    .gap(space::S4)
                    .child(ui::skeleton(column, poster.1).radius(radius::XL))
                    .child(ui::skeleton(column * 0.55, 24.0).radius(radius::MD)),
            )
        })
        .collect::<Vec<_>>();
    viewport(grid(cards, gap, pad, py))
}

fn error_body(profile_id: &str, message: String) -> El {
    let profile = profile_id.to_owned();
    let retry = Button::new("Retry")
        .key("apps/retry")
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

fn card_key(card: &AppCardData) -> String {
    format!("{CARD_PREFIX}{}", card.id)
}

/// Card view models for one profile, built at most once per domain revision and filter.
///
/// A focus move, arrow press or pointer hover recommits this screen; without the cache every one
/// of those commits cloned the whole `App` list (with every pipeline string) and re-sorted it.
/// The cache key covers the two view inputs (profile, filter) and `DomainState::apps_revision`,
/// which the domain bumps on any load, lobby event or finished image pull.
fn cards_for<'a>(s: &'a State, profile_id: &str, data: &AppsData) -> Ref<'a, Vec<AppCardData>> {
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

fn app_card(
    s: &State,
    cx: &Cx<State>,
    profile_id: &str,
    card: &AppCardData,
    poster: (f32, f32),
) -> El {
    let c = palette();
    let key = card_key(card);
    let focused = s.focus.current() == Some(key.as_str());

    let profile = profile_id.to_owned();
    let app_id = card.id.clone();
    let lift = crate::focus::focus_lift(s, &key);
    col()
        .key(key)
        .role("button")
        .label(format!("Actions for {}", card.title))
        .focusable(true)
        .focus_on_press()
        .press_on_return()
        .motion(motion::LIFT)
        .w_full()
        .radius(radius::XL)
        .hover_brightness(1.06)
        .press_scale(0.985)
        // Dioxus `focus-visible:-top-1`: the card lifts 4 pt and does not scale.
        .offset(0.0, lift)
        // A couch-distance ring: 4 pt wide, 4 pt clear of the poster.
        .focus_ring(4.0, 4.0, c.ring)
        .focus_ring_radius(radius::XL + 4.0)
        .on_press_tx(move |s: &mut State, tx: &mut Tx| {
            dialogs::open(
                s,
                tx,
                Dialog::AppActions {
                    profile_id: profile.clone(),
                    app_id: app_id.clone(),
                },
            );
        })
        .child(app_poster(s, cx, card, poster, focused))
        .child(caption(card))
}

fn app_poster(
    s: &State,
    cx: &Cx<State>,
    card: &AppCardData,
    poster: (f32, f32),
    focused: bool,
) -> El {
    let c = palette();
    let (w, h) = poster;
    let inset = 16.0;
    let unavailable = card.status.kind == AppStatusKind::MissingImage;
    let playing = card.status.kind == AppStatusKind::Playing;

    let artwork = match card.source.icon_png_path.as_deref() {
        Some(path) if !path.trim().is_empty() => {
            let cover = crate::images::cover(s, cx, Some(path), poster, &card.title);
            if unavailable {
                cover.layer_opacity(0.45)
            } else {
                cover
            }
        }
        // The Dioxus coverless card keeps the name on the poster so it stays recognisable.
        _ => el().size(w, h).center().padding(space::S6).child(
            text(card.title.clone())
                .font(type_::CARD_TITLE)
                .color(c.muted_foreground)
                .align(rune::Align::Center)
                .wrap(),
        ),
    }
    .absolute(0.0, 0.0);

    let pull = crate::domain::apps::docker_image(&card.source).and_then(|image| {
        let kind = s.domain.pulls.kind(image)?;
        Some((kind, s.domain.pulls.progress(image)))
    });

    // Badges, top right (`absolute inset-x-4 top-4 … sm:inset-x-6 sm:top-6`).
    let mut badges = col().items_end().gap(space::S2);
    if card.supports_hdr {
        badges = badges.child(ui::badge(BadgeVariant::Warning, "HDR"));
    }
    if let Some((kind, progress)) = pull {
        badges = badges.child(ui::badge(
            BadgeVariant::Warning,
            format!("{} {progress}%", kind.progress_label()),
        ));
    } else if unavailable {
        badges = badges.child(ui::badge(BadgeVariant::Overlay, "Not installed"));
    }
    if playing {
        badges = badges.child(status_pill(c.success, "Playing"));
    }

    let show_runner = card.runner != "Docker";
    let top = row()
        .absolute(inset, inset)
        .w(w - inset * 2.0)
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

    let mut poster_el = col()
        .key("apps/poster")
        .w_full()
        .aspect_ratio(CARD_ASPECT)
        .radius(radius::XL)
        .border(
            2.0,
            if focused {
                c.ring.alpha(0.6)
            } else {
                c.border.alpha(0.7)
            },
        )
        .fill(c.card)
        // The poster clips its artwork/progress, never the focusable card itself.
        .clip_rounded(radius::XL)
        .child(artwork)
        .child(top);

    if let Some((_, value)) = pull {
        poster_el = poster_el.child(
            el().absolute(inset, h - inset - 6.0)
                .w(w - inset * 2.0)
                .child(ui::progress(value, ProgressTone::Warning)),
        );
    }

    poster_el
}

fn caption(card: &AppCardData) -> El {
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
                .color(c.card_foreground),
        )
}

/// A focus-aware status pill with a leading dot (Dioxus `StatusBadge`/`PullBadge`).
fn status_pill(dot: rune::Color, label: &str) -> El {
    let c = palette();
    row()
        .h_fit()
        .items_center()
        .gap(space::S1_5)
        .px(space::S3)
        .py(space::S1)
        .radius(radius::FULL)
        .fill(c.overlay_badge)
        .a11y_hidden()
        .child(el().size(8.0, 8.0).radius(radius::FULL).fill(dot))
        .child(
            text(label.to_owned())
                .font(type_::BADGE)
                .text_case(rune::TextCase::Uppercase)
                .color(c.muted_foreground),
        )
}

// ---------------------------------------------------------------------------
// Focus boot
// ---------------------------------------------------------------------------

/// First laid-out frame: the Dioxus app autofocuses the first card (or the Retry button of the
/// error alert). A scene may seed `apps/card/<id>` (see [`scene_scrolled`]); otherwise the screen
/// takes focus even if the shell's first focusable was its back button, like the Dioxus autofocus.
fn boot(s: &mut State, tx: &mut Tx, target: &str) {
    if s.apps.booted {
        return;
    }
    s.apps.booted = true;
    if let Some(key) = s.focus.current().map(str::to_owned) {
        if let Some(seeded) = key.strip_prefix(CARD_PREFIX) {
            if !seeded.is_empty() {
                crate::focus::focus_key(s, tx, key);
            }
            return;
        }
    }
    if target.is_empty() {
        crate::focus::on_screen_changed(s, tx);
    } else {
        crate::focus::focus_key(s, tx, target.to_owned());
    }
}

// ---------------------------------------------------------------------------
// Scenes (`--scene apps`, `apps-loading`, `apps-error`, `apps-empty`, `apps-pulling`,
// `apps-scrolled`, `apps-covers`)
// ---------------------------------------------------------------------------

fn scene_common(s: &mut State, profile_id: &str) {
    crate::fixtures::fill(s);
    s.screen = Screen::ProfileApps {
        profile_id: profile_id.to_owned(),
    };
    s.images.fixtures = true;
}

/// 12 apps, one playing (Arcade 02), one missing image (Arcade 09), no pull in flight.
pub fn scene_apps(s: &mut State) {
    scene_common(s, crate::fixtures::STRESS_PROFILE_ID);
    s.domain.pulls = crate::domain::ImagePullsState::default();
    decorate_covers(s, crate::fixtures::STRESS_PROFILE_ID);
}

/// Proof that the cover path decodes real Wolf icons: Alice's 3 apps (remote cover + icon).
pub fn scene_covers(s: &mut State) {
    scene_common(s, crate::fixtures::ALICE_PROFILE_ID);
    s.domain.pulls = crate::domain::ImagePullsState::default();
}

pub fn scene_loading(s: &mut State) {
    scene_common(s, crate::fixtures::STRESS_PROFILE_ID);
    s.domain.profile_apps.insert(
        crate::fixtures::STRESS_PROFILE_ID.to_owned(),
        Loadable::Loading,
    );
}

pub fn scene_error(s: &mut State) {
    scene_common(s, crate::fixtures::STRESS_PROFILE_ID);
    s.domain.profile_apps.insert(
        crate::fixtures::STRESS_PROFILE_ID.to_owned(),
        Loadable::Failed(crate::domain::apps::APPS_LOAD_ERROR.to_owned()),
    );
}

pub fn scene_empty(s: &mut State) {
    scene_common(s, crate::fixtures::EMPTY_PROFILE_ID);
    s.domain.profile_apps.insert(
        crate::fixtures::EMPTY_PROFILE_ID.to_owned(),
        Loadable::Ready(crate::fixtures::apps_data(
            crate::fixtures::EMPTY_PROFILE_ID,
        )),
    );
}

/// A Docker image pull at 42 %: Arcade 08 uses the Steam image, so its card shows the badge and
/// the per-card progress bar. Focus is seeded on it so the snapshot proves the scrolled card.
pub fn scene_pulling(s: &mut State) {
    scene_common(s, crate::fixtures::STRESS_PROFILE_ID);
    decorate_covers(s, crate::fixtures::STRESS_PROFILE_ID);
    crate::fixtures::fill_pull(s);
    let profile_id = crate::fixtures::STRESS_PROFILE_ID;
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
pub fn scene_scrolled(s: &mut State) {
    scene_apps(s);
    let profile_id = crate::fixtures::STRESS_PROFILE_ID;
    let last = s
        .domain
        .apps_ready(profile_id)
        .and_then(|data| cards_for(s, profile_id, data).last().cloned())
        .map(|card| card_key(&card));
    if let Some(key) = last {
        s.focus.seed(key);
    }
}

/// The stress profile's synthetic process apps have no icon paths. Give them the dev Wolf's
/// checked-in fixture icons so the proof snapshot exercises the real `images::cover` path (data
/// is otherwise untouched). The Dioxus app would draw these coverless.
fn decorate_covers(s: &mut State, profile_id: &str) {
    const ICONS: [&str; 4] = [
        "icons/blue.png",
        "icons/green.png",
        "icons/orange.png",
        "icons/purple.png",
    ];
    let Some(data) = s
        .domain
        .profile_apps
        .get_mut(profile_id)
        .and_then(Loadable::ready_mut)
    else {
        return;
    };
    for (index, app) in data.apps.iter_mut().enumerate() {
        if app.icon_png_path.as_deref().is_none_or(str::is_empty) {
            app.icon_png_path = Some(ICONS[index % ICONS.len()].to_owned());
        }
    }
}

#[cfg(test)]
mod tests {
    use rune::{App, AppSpec, Env, Key, KeyEvent, Mods, Runtime};

    use super::*;
    use crate::fixtures;

    fn scene_state() -> State {
        let mut s = State::default();
        s.images.fixtures = true;
        scene_apps(&mut s);
        s
    }

    fn runtime_with(state: State) -> Runtime<State> {
        // These states only need rendering (no controller routing), so a plain Runtime is enough.
        let mut rt = Runtime::new(
            state,
            crate::screens::view,
            (1280.0, 720.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);
        rt
    }

    fn runtime() -> Runtime<State> {
        let app = App::new(AppSpec::new(
            "apps-test",
            (1280.0, 720.0),
            scene_state,
            crate::screens::view,
        ))
        .on_key_capture(crate::input::on_key_capture);
        let mut rt = app.headless_runtime((1280.0, 720.0), Env::new(true, 1.0));
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..60 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn key(rt: &mut Runtime<State>, key: Key) {
        rt.key(KeyEvent {
            key,
            mods: Mods::default(),
        });
        settle(rt);
    }

    fn focused(rt: &Runtime<State>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    fn card_ids(s: &State) -> Vec<String> {
        cards_for(
            s,
            fixtures::STRESS_PROFILE_ID,
            s.domain
                .apps_ready(fixtures::STRESS_PROFILE_ID)
                .expect("apps fixture is ready"),
        )
        .iter()
        .map(|card| card.id.clone())
        .collect()
    }

    fn rect_of(rt: &Runtime<State>, key: &str) -> [f32; 4] {
        rt.elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("element {key:?} missing"))
            .target
    }

    fn first_row_columns(rt: &Runtime<State>, ids: &[String]) -> usize {
        let ys = ids
            .iter()
            .map(|id| rect_of(rt, &format!("{CARD_PREFIX}{id}"))[1])
            .collect::<Vec<_>>();
        // The focused card lifts 4 pt on its spring, so compare with a small tolerance.
        ys.iter().filter(|y| (*y - ys[0]).abs() < 8.0).count()
    }

    #[test]
    fn boot_focuses_the_first_card() {
        let rt = runtime();
        let ids = card_ids(&rt.state);
        assert_eq!(
            focused(&rt),
            Some(format!("{CARD_PREFIX}{}", ids[0])),
            "the Dioxus app autofocuses the first card"
        );
    }

    #[test]
    fn down_from_row_one_col_two_lands_on_row_two_col_two() {
        let mut rt = runtime();
        let ids = card_ids(&rt.state);
        let col = first_row_columns(&rt, &ids);
        assert!(col >= 2, "a 1280 pt window shows at least two columns");
        let start = format!("{CARD_PREFIX}{}", ids[1]);
        let start_key = start.clone();
        rt.update(move |s, tx| crate::focus::focus_key(s, tx, start_key));
        settle(&mut rt);

        let above = rect_of(&rt, &start);
        key(&mut rt, Key::Down);

        let expected = format!("{CARD_PREFIX}{}", ids[1 + col]);
        assert_eq!(
            focused(&rt),
            Some(expected.clone()),
            "Down keeps the column, it does not take the next index"
        );
        let below = rect_of(&rt, &expected);
        assert!(below[1] > above[1], "the card below is lower on screen");
        assert!(
            (below[0] - above[0]).abs() < 1.0,
            "the cards share a column ({above:?} vs {below:?})"
        );
    }

    #[test]
    fn pressing_a_card_opens_the_app_actions_dialog() {
        let mut rt = runtime();
        let id = card_ids(&rt.state)[2].clone();
        let key = format!("{CARD_PREFIX}{id}");
        rt.click(&key);
        settle(&mut rt);
        assert_eq!(
            rt.state.dialogs.open,
            Some(Dialog::AppActions {
                profile_id: fixtures::STRESS_PROFILE_ID.to_owned(),
                app_id: id,
            })
        );
    }

    #[test]
    fn down_to_the_last_row_scrolls_the_focused_card_into_the_viewport() {
        let mut rt = runtime();
        let ids = card_ids(&rt.state);
        let col = first_row_columns(&rt, &ids);
        let rows = ids.len().div_ceil(col);
        let last_row_first = format!("{CARD_PREFIX}{}", ids[(rows - 1) * col]);
        let first = format!("{CARD_PREFIX}{}", ids[0]);
        let first_before = rt.presented(&first).expect("first card drawn").0;

        for _ in 1..rows {
            key(&mut rt, Key::Down);
        }
        settle(&mut rt);
        assert_eq!(
            focused(&rt),
            Some(last_row_first.clone()),
            "Down walks column one to the last row"
        );

        let viewport = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(SCROLL_KEY))
            .expect("the grid scroll viewport exists")
            .rect;
        let card = rt.presented(&last_row_first).expect("focused card drawn").0;
        // The focused card lifts 4 pt and grows 2 % on its spring (`focus-visible:-top-1` in
        // Dioxus), so its drawn rect can poke a few points past the viewport edge that its
        // layout box fits in. Allow the lift, not a card that is actually clipped.
        let lift = 8.0;
        assert!(
            card[1] >= viewport[1] - lift && card[1] + card[3] <= viewport[1] + viewport[3] + lift,
            "focused card {card:?} must sit inside the scroll viewport {viewport:?}"
        );
        let first_after = rt.presented(&first).expect("first card drawn").0;
        assert!(
            first_after[1] < first_before[1] - 1.0,
            "the content scrolled up (card 0 {first_before:?} -> {first_after:?})"
        );
    }

    #[test]
    fn page_scrolls_the_grid_and_returns_true() {
        let mut rt = runtime();
        let ids = card_ids(&rt.state);
        let first = format!("{CARD_PREFIX}{}", ids[0]);
        let before = rt.presented(&first).expect("first card drawn").0[1];
        let handled = std::cell::Cell::new(false);
        rt.update(|s, tx| handled.set(page(s, tx, 1)));
        assert!(handled.get());
        settle(&mut rt);
        let after = rt.presented(&first).expect("first card drawn").0[1];
        assert!(
            after < before - 1.0,
            "PageDown scrolls the grid ({before} -> {after})"
        );
    }

    #[test]
    fn filter_switching_sorts_alphabetically_and_refocuses() {
        let mut rt = runtime();
        rt.click("apps/filter/alphabetical");
        settle(&mut rt);
        assert_eq!(rt.state.apps.filter, AppFilter::Alphabetical);
        assert!(
            focused(&rt)
                .as_deref()
                .is_some_and(|key| key.starts_with(CARD_PREFIX)),
            "focus moves back into the grid after switching the filter"
        );
    }

    #[test]
    fn menu_focuses_the_active_sort_filter() {
        let mut rt = runtime();
        rt.update(|s, tx| {
            assert!(focus_filter(s, tx));
        });
        settle(&mut rt);
        assert_eq!(focused(&rt).as_deref(), Some("apps/filter/available"));
    }

    #[test]
    fn empty_state_shows_the_dioxus_wording() {
        let mut s = State::default();
        s.images.fixtures = true;
        scene_empty(&mut s);
        let rt = runtime_with(s);
        let text = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.text)
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("No apps found"), "{text}");
        assert!(
            text.contains("Add apps to this Wolf profile before launching a Moonlight session."),
            "{text}"
        );
    }

    #[test]
    fn error_state_shows_the_dioxus_alert_and_a_focusable_retry() {
        let mut s = State::default();
        s.images.fixtures = true;
        scene_error(&mut s);
        let rt = runtime_with(s);
        let elements = rt.elements();
        let text = elements
            .iter()
            .filter_map(|e| e.text.clone())
            .collect::<Vec<_>>()
            .join("\n");
        assert!(text.contains("Apps unavailable"), "{text}");
        assert!(
            text.contains(crate::domain::apps::APPS_LOAD_ERROR),
            "{text}"
        );
        let retry = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("apps/retry"))
            .expect("Retry button");
        assert!(retry.focusable, "Retry is reachable with a controller");
    }

    #[test]
    fn loading_state_draws_a_skeleton_grid_with_no_focusable_cards() {
        let mut s = State::default();
        s.images.fixtures = true;
        scene_loading(&mut s);
        let rt = runtime_with(s);
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.key.as_deref().is_some_and(|k| k.starts_with(CARD_PREFIX))),
            "no app cards while loading"
        );
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some(SCROLL_KEY)),
            "the skeleton grid lives in the same scroll viewport"
        );
    }

    #[test]
    fn the_screen_at_rest_draws_no_frames() {
        let mut rt = runtime();
        // Land on a card with covers decoded and springs settled.
        settle(&mut rt);
        assert!(
            rt.wake_deadline().is_none(),
            "a settled apps screen must not schedule a wake"
        );
        for i in 0..60 {
            assert!(
                !rt.frame(1.0 / 60.0),
                "frame {i}: an idle apps screen draws nothing"
            );
        }
    }
}
