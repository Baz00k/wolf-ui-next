//! Icon / cover image loading from the Wolf API with caching. OWNER: images agent.
//!
//! Mirrors `crates/wolf-ui/src/domain/image_loader.rs`: a path (relative icon path or an
//! absolute http(s) URL) is turned into bytes by `wolf_api::utils().icon(path)` and decoded into
//! drawable pixels, at the size it will be drawn.
//!
//! How it works:
//!
//! - `ImageCache` (created lazily with the [`rune::Waker`] that `AppSpec::setup` hands us) decodes
//!   on Rune's decoder threads and wakes the window when the pixels are ready. The UI thread never
//!   decodes or blocks. The bytes are fetched by `Api::run` on the tokio runtime.
//!   The waker is installed by [`ImagesState::wake_on_load`] (before `setup`): it applies an
//!   `AppHandle::update` that commits the view, because a bare window wake on a settled screen is
//!   only a poll and would leave the placeholder drawn. One decode, one commit; nothing polls.
//! - `ImagesState` keeps one entry per path: `Ready { image, .. }`, `Failed`, or nothing plus an
//!   in-flight marker. `icon()` is called from `view` and may only touch `&State`, so all of that
//!   lives behind interior mutability; the first `icon()` call for a path spawns its fetch, and a
//!   second concurrent request for the same path only draws the loading placeholder (dedupe).
//! - Once an entry exists it is never fetched again, and decoded once per display size (a later,
//!   larger request re-decodes from the bytes it kept). Rune's `ImageCache` is also
//!   content-addressed, so two paths that return the same bytes share one decode.
//! - Headless runs (`--snap`, `--scene`, tests) have no API: [`ImagesState::fixtures`] reads
//!   `fixtures/images/<basename of path>` instead, and waits for the decode so a snapshot is
//!   deterministic. The snapshots that prove this module live in `/tmp/wolf-rune-proof/images/`.
//! - A missing icon, an API error, a corrupt payload, or an empty path renders the Dioxus app's
//!   fallback: a monogram tile in the element's size, never a blank hole.
//! - Nothing polls. A resting window costs zero frames; it keeps the decoded pixels (~277 KiB per
//!   200×266 icon, mips included) and drops its atlas pages as Rune normally does.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rune::tok::type_;
use rune::{
    AppHandle, Color, Cx, El, Image, ImageCache, SurfaceFit, TextStyle, Waker, col, el, row, text,
};

use crate::api::Api;
use crate::state::State;

/// Profile avatar diameter in the Dioxus app (`h-44 w-44`, a circle).
pub const AVATAR: f32 = 176.0;
/// App cover card size in the Dioxus app (`aspect-[3/4]` at one grid column).
pub const COVER: (f32, f32) = (200.0, 267.0);
/// Corner radius of a cover card (`rounded-lg`).
pub const COVER_RADIUS: f32 = 8.0;
/// Every icon decodes at the largest card size that can show it (the cover height), whatever slot
/// asks first. Wolf configs usually reuse one icon for a profile avatar and its app cover, so one
/// decode per path then serves every card; mips keep the smaller draws sharp.
const ICON_MAX_PT: f32 = COVER.1;

const PLACEHOLDER_FILL: Color = Color {
    r: 0.13,
    g: 0.13,
    b: 0.145,
    a: 1.0,
};
const PLACEHOLDER_BORDER: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.05,
};
const FALLBACK_FILL: Color = Color {
    r: 1.0,
    g: 1.0,
    b: 1.0,
    a: 0.07,
};

/// One icon path's cache entry.
enum Entry {
    /// Bytes are in the decoder (or decoded). `px` is the target device-pixel size the image was
    /// loaded at; `bytes` are kept so a later, larger request can re-decode without the network.
    Ready {
        image: Image,
        px: f32,
        bytes: Arc<[u8]>,
    },
    /// The fetch or decode failed; draw the monogram from now on and never ask again.
    Failed,
}

/// Everything the images feature owns. Add one field (`State::images`).
#[derive(Default)]
pub struct ImagesState {
    /// Read icons from `fixtures/images/` instead of the Wolf API (headless scenes and tests).
    /// `setup` turns this on for `rune::is_headless()` runs; a scene may set it earlier.
    pub fixtures: bool,
    /// Waker for the lazily created [`ImageCache`]; `setup` installs Rune's window waker.
    waker: Option<Waker>,
    cache: OnceCell<ImageCache>,
    entries: RefCell<HashMap<Arc<str>, Entry>>,
    /// Paths with a fetch or decode in flight, so concurrent `view` builds do not spawn twice.
    inflight: RefCell<HashSet<Arc<str>>>,
    /// Grayscale + dim variants for app cards whose image is not installed (Dioxus
    /// `grayscale brightness-40`). One entry per source image signature: a focus rebuild must
    /// never rescan the pixels.
    dimmed: RefCell<HashMap<(u64, u64), rune::Pixels>>,
    /// Decodes handed to `ImageCache` (fixture or API bytes). Proof for the dedupe tests.
    loads: Cell<usize>,
    /// API icon fetches started. Proof for the dedupe tests.
    fetches: Cell<usize>,
    /// Decodes that finished and woke the app. Proof for the redraw test.
    completed: Cell<usize>,
    /// `resolve` calls, i.e. view builds that asked for an icon. Proof that a decode's wake
    /// re-ran the view rather than only repainting the placeholder.
    #[cfg(test)]
    resolves: Cell<usize>,
}

impl ImagesState {
    /// The waker the decode threads call when an image becomes ready: it *commits* the view so
    /// the element that was waiting on the decode draws the pixels.
    ///
    /// A plain window wake is not enough. On a settled screen Rune merges it into a poll and,
    /// since the tree has not changed, decides there is nothing to draw; the placeholder stays
    /// until unrelated input commits a frame. The decoded pixels are already in the cache, so
    /// one `AppHandle::update` is all the repaint this needs — no timer, nothing while idle.
    /// Install it before `setup` runs (`state::initial_state` does), so the lazily created
    /// `ImageCache` gets it.
    pub fn wake_on_load(&mut self, handle: &AppHandle<State>) {
        let handle = handle.clone();
        self.waker = Some(Arc::new(move || {
            handle.update(|s, tx| {
                s.images.completed.set(s.images.completed.get() + 1);
                tx.instant();
            });
        }));
    }

    fn cache(&self) -> &ImageCache {
        self.cache
            .get_or_init(|| ImageCache::new(self.waker.clone().unwrap_or_else(|| Arc::new(|| {}))))
    }

    fn load(&self, bytes: Arc<[u8]>, px: f32) -> Image {
        self.loads.set(self.loads.get() + 1);
        // `px` is already a device-pixel target, so decode scaled to exactly that many pixels.
        self.cache().load_scaled(bytes, px, 1.0)
    }

    fn finish_fetch(&self, key: &Arc<str>, px: f32, result: Result<Vec<u8>, wolf_api::ApiError>) {
        self.inflight.borrow_mut().remove(key);
        let bytes: Arc<[u8]> = match result {
            Ok(bytes) if !bytes.is_empty() => bytes.into(),
            _ => {
                self.entries.borrow_mut().insert(key.clone(), Entry::Failed);
                return;
            }
        };
        let image = self.load(bytes.clone(), px);
        self.entries
            .borrow_mut()
            .insert(key.clone(), Entry::Ready { image, px, bytes });
    }

    fn mark_pending(&self, path: &str) {
        self.inflight.borrow_mut().insert(Arc::from(path));
    }

    fn mark_failed(&self, path: &str) {
        self.entries
            .borrow_mut()
            .insert(Arc::from(path), Entry::Failed);
    }
}

/// `AppSpec::setup`: create the decode waker and pick fixture mode. Runs before the first `view`.
pub fn setup(s: &mut State, waker: Waker) {
    // A scene that ran first may have asked for fixtures explicitly; never turn that back off.
    s.images.fixtures |= rune::is_headless();
    // `main` installs the app-committing waker before this runs (see `wake_on_load`); the host
    // waker is the fallback for tests and for a state built without services.
    if s.images.waker.is_none() {
        s.images.waker = Some(waker);
    }
}

/// Was this icon path loaded (or refused) before, without asking the network?
#[cfg(test)]
fn status(s: &State, path: &str) -> Status {
    match s.images.entries.borrow().get(path.trim()) {
        Some(Entry::Failed) => Status::Failed,
        Some(Entry::Ready { image, .. }) if image.size().is_some() => Status::Ready,
        Some(Entry::Ready { image, .. }) if image.is_ready() => Status::Failed,
        Some(Entry::Ready { .. }) => Status::Pending,
        None if s.images.inflight.borrow().contains(path.trim()) => Status::Pending,
        None => Status::Missing,
    }
}

/// Test seam for the API's apply step: the bytes are in, off-thread decode starts, and the
/// decode-completion waker commits the view later (see `wake_on_load`).
#[cfg(test)]
pub fn finish_fetch_for_test(
    s: &State,
    path: &str,
    px: f32,
    result: Result<Vec<u8>, wolf_api::ApiError>,
) {
    s.images.finish_fetch(&Arc::from(path), px, result);
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Status {
    /// Decoded and drawable.
    Ready,
    /// Fetching or decoding.
    Pending,
    /// Fetch or decode failed; the monogram is showing.
    Failed,
    /// Never requested.
    Missing,
}

/// Snapshot of the cache cost, for the demo screen footer, logs and tests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    pub entries: usize,
    pub ready: usize,
    pub pending: usize,
    pub failed: usize,
    /// Sum of `Image::decoded_bytes` over unique decodes (mips included).
    pub decoded_bytes: usize,
    /// Decodes handed to the image cache.
    pub loads: usize,
    /// API icon fetches started.
    pub fetches: usize,
    /// Decode completions that woke the app to draw them.
    pub completed: usize,
}

pub fn stats(s: &State) -> Stats {
    let entries = s.images.entries.borrow();
    let mut stats = Stats {
        entries: entries.len(),
        loads: s.images.loads.get(),
        fetches: s.images.fetches.get(),
        completed: s.images.completed.get(),
        ..Stats::default()
    };
    let mut seen = HashSet::new();
    for entry in entries.values() {
        match entry {
            Entry::Failed => stats.failed += 1,
            Entry::Ready { image, .. } => {
                if image.size().is_some() {
                    stats.ready += 1;
                } else if image.is_ready() {
                    stats.failed += 1;
                } else {
                    stats.pending += 1;
                }
                if seen.insert(image.id()) {
                    stats.decoded_bytes += image.decoded_bytes();
                }
            }
        }
    }
    stats
}

/// Warm the cache for `paths` before they are drawn (a profile list's avatars, say), at `scale`
/// device pixels per point (`Cx::env().scale`). In fixture mode this loads and decodes
/// synchronously, so a headless scene is complete before its first frame. In API mode it starts
/// each fetch exactly once.
#[cfg(test)]
fn preload(s: &State, paths: &[&str], scale: f32) {
    for path in paths {
        let _ = resolve(s, Some(path), AVATAR.max(COVER.1), scale);
    }
}

/// Draws an icon or cover at `size` points, `radius` (8 pt, the Dioxus `rounded-lg`).
///
/// Image while loading, monogram when the icon is missing or broken. `label` is the
/// accessibility name (the profile or app title).
pub fn icon(s: &State, cx: &Cx<State>, path: Option<&str>, size: (f32, f32), label: &str) -> El {
    tile(s, cx, path, size, label, COVER_RADIUS)
}

/// A round profile avatar, `diameter` points across (`h-44 w-44 rounded-full`).
pub fn avatar(s: &State, cx: &Cx<State>, path: Option<&str>, diameter: f32, label: &str) -> El {
    tile(s, cx, path, (diameter, diameter), label, diameter * 0.5)
}

/// An app cover (`aspect-[3/4]`, `rounded-lg`), cover-fit like `object-cover`.
pub fn cover(s: &State, cx: &Cx<State>, path: Option<&str>, size: (f32, f32), label: &str) -> El {
    icon(s, cx, path, size, label)
}

/// An app cover for an app whose Docker image is not installed: the Dioxus card draws it with
/// `grayscale brightness-40`. The filter runs once per source image and is cached; a focus or
/// hover rebuild reuses the same handle.
pub fn cover_unavailable(
    s: &State,
    cx: &Cx<State>,
    path: Option<&str>,
    size: (f32, f32),
    label: &str,
) -> El {
    let (w, h) = size;
    match resolve(s, path, w.max(h), cx.env().scale) {
        Resolved::Ready(pixels) => el()
            .size(w, h)
            .radius(COVER_RADIUS)
            .role("img")
            .label(label)
            .pixels_fit(&s.images.dimmed(&pixels), SurfaceFit::Fill),
        // Loading and failure draw the ordinary placeholder / monogram.
        _ => tile(s, cx, path, size, label, COVER_RADIUS),
    }
}

impl ImagesState {
    /// The `grayscale(1) brightness(0.4)` copy of `pixels`, computed once per decoded source.
    fn dimmed(&self, pixels: &rune::Pixels) -> rune::Pixels {
        let signature = pixels.signature();
        if let Some(cached) = self.dimmed.borrow().get(&signature) {
            return cached.clone();
        }
        let Some((width, height, mut rgba)) = pixels.to_rgba() else {
            return pixels.clone();
        };
        for px in rgba.as_chunks_mut::<4>().0 {
            // CSS grayscale's luminance weights on the sRGB channels, then brightness(0.4).
            let luma =
                (0.2126 * f32::from(px[0]) + 0.7152 * f32::from(px[1]) + 0.0722 * f32::from(px[2]))
                    * 0.4;
            let luma = luma.clamp(0.0, 255.0) as u8;
            px[0] = luma;
            px[1] = luma;
            px[2] = luma;
        }
        let dimmed = rune::Pixels::from_rgba(width, height, rgba);
        self.dimmed.borrow_mut().insert(signature, dimmed.clone());
        dimmed
    }
}

fn tile(
    s: &State,
    cx: &Cx<State>,
    path: Option<&str>,
    size: (f32, f32),
    label: &str,
    radius: f32,
) -> El {
    let (w, h) = size;
    let box_el = el().size(w, h).radius(radius).role("img").label(label);
    match resolve(s, path, w.max(h), cx.env().scale) {
        Resolved::Ready(pixels) => box_el.pixels_fit(&pixels, SurfaceFit::Fill),
        Resolved::Pending => box_el
            .fill(PLACEHOLDER_FILL)
            .border(1.0, PLACEHOLDER_BORDER),
        Resolved::Failed => {
            let initial = monogram(path, label);
            let size = (w.min(h) * 0.38).clamp(18.0, 96.0);
            box_el.fill(FALLBACK_FILL).center().child(
                text(initial)
                    .font(TextStyle::new(size, 600.0))
                    .color(Color::WHITE.alpha(0.55)),
            )
        }
    }
}

/// One letter for the fallback tile: the label's first character, else the path's.
fn monogram(path: Option<&str>, label: &str) -> String {
    let label = label.trim();
    if let Some(c) = label.chars().next() {
        return c.to_uppercase().to_string();
    }
    path.and_then(fixture_name)
        .and_then(|name| name.chars().next())
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_else(|| "•".to_owned())
}

enum Resolved {
    Ready(rune::Pixels),
    Pending,
    Failed,
}

/// Resolve a path to drawable pixels, starting a fetch on the first request. Never called off the
/// UI thread; the decode and the network both happen elsewhere.
fn resolve(s: &State, path: Option<&str>, max_pt: f32, scale: f32) -> Resolved {
    #[cfg(test)]
    s.images.resolves.set(s.images.resolves.get() + 1);
    let path = path.map(str::trim).filter(|p| !p.is_empty());
    let Some(path) = path else {
        return Resolved::Failed;
    };
    // One canonical target per path: the biggest card slot, at this window's scale.
    let target_pt = max_pt.max(ICON_MAX_PT);
    let px = (target_pt * scale.max(0.5)).ceil().clamp(16.0, 2048.0);
    let key: Arc<str> = Arc::from(path);

    enum Hit {
        Ready(rune::Pixels),
        /// Re-decode needed at a larger size: `bytes` re-decode at `px`, while `keep` (the old,
        /// already decoded pixels) keeps drawing for this frame.
        Upgrade {
            bytes: Arc<[u8]>,
            px: f32,
            keep: rune::Pixels,
        },
        Pending,
        Failed,
        /// Decoded but broken; record the failure once, outside the map borrow.
        DecodeFailed,
        Miss,
    }

    let hit = {
        let entries = s.images.entries.borrow();
        match entries.get(&key) {
            Some(Entry::Failed) => Hit::Failed,
            Some(Entry::Ready {
                image,
                px: have,
                bytes,
            }) => {
                if image.size().is_some() {
                    if *have + 4.0 < px {
                        Hit::Upgrade {
                            bytes: bytes.clone(),
                            px,
                            keep: image.pixels().clone(),
                        }
                    } else {
                        Hit::Ready(image.pixels().clone())
                    }
                } else if image.is_ready() {
                    Hit::DecodeFailed
                } else {
                    Hit::Pending
                }
            }
            None => Hit::Miss,
        }
    };

    match hit {
        Hit::Ready(pixels) => Resolved::Ready(pixels),
        Hit::Failed => Resolved::Failed,
        Hit::Pending => Resolved::Pending,
        Hit::DecodeFailed => {
            s.images.entries.borrow_mut().insert(key, Entry::Failed);
            Resolved::Failed
        }
        Hit::Upgrade { bytes, px, keep } => {
            let image = s.images.load(bytes.clone(), px);
            s.images
                .entries
                .borrow_mut()
                .insert(key, Entry::Ready { image, px, bytes });
            // Draw the smaller decode for one frame rather than a hole; the decode waker repaints.
            Resolved::Ready(keep)
        }
        Hit::Miss => {
            if s.images.inflight.borrow().contains(&key) {
                return Resolved::Pending;
            }
            if s.images.fixtures {
                match load_fixture(s, &key, px) {
                    Some(image) => Resolved::Ready(image),
                    None => {
                        s.images.entries.borrow_mut().insert(key, Entry::Failed);
                        Resolved::Failed
                    }
                }
            } else if let Some(api) = &s.api {
                s.images.inflight.borrow_mut().insert(key.clone());
                s.images.fetches.set(s.images.fetches.get() + 1);
                spawn_fetch(api, key, px);
                Resolved::Pending
            } else {
                // Services have not started yet: the placeholder until the first fetch.
                Resolved::Pending
            }
        }
    }
}

fn spawn_fetch(api: &Api, key: Arc<str>, px: f32) {
    let api = api.clone();
    let path = key.clone();
    api.run(
        move |client| async move { client.utils().icon(&path).await },
        move |s, tx, result| {
            s.images.finish_fetch(&key, px, result);
            tx.instant();
        },
    );
}

/// Load a fixture for `path` and decode it before returning (headless only, so the snapshot is
/// deterministic). Returns the drawable pixels on success.
fn load_fixture(s: &State, path: &str, px: f32) -> Option<rune::Pixels> {
    let bytes: Arc<[u8]> = std::fs::read(fixture_file(path)?).ok()?.into();
    let image = s.images.load(bytes.clone(), px);
    // Headless runs have no frame to wait for; block on the decode so `--snap` sees the icon.
    if image.wait().is_err() {
        return None;
    }
    let pixels = image.pixels().clone();
    s.images
        .entries
        .borrow_mut()
        .insert(Arc::from(path), Entry::Ready { image, px, bytes });
    Some(pixels)
}

/// `fixtures/images/` (checked into this crate; the dev Wolf API's seeded icons plus one remote
/// cover). Compiled-in path, so it also works from tests and any working directory.
pub fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("fixtures/images")
}

/// The fixture file for an icon path: the last path segment, sanitized. `/etc/wolf/covers/A.png`,
/// `icons/blue.png` and `https://…/test_ball_icon.png?x=1` map to `A.png`, `blue.png`,
/// `test_ball_icon.png`.
pub fn fixture_name(path: &str) -> Option<String> {
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    let stem = path
        .split(['?', '#'])
        .next()
        .unwrap_or(path)
        .trim_end_matches('/');
    let base = stem.rsplit('/').next().unwrap_or(stem);
    let base = base.rsplit('\\').next().unwrap_or(base);
    let clean: String = base
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
        .collect();
    (!clean.is_empty() && clean != "." && clean != "..").then_some(clean)
}

fn fixture_file(path: &str) -> Option<PathBuf> {
    let file = fixture_dir().join(fixture_name(path)?);
    file.is_file().then_some(file)
}

// ---------------------------------------------------------------------------
// Demo scene: proof that icons, placeholder and fallback all draw.
// ---------------------------------------------------------------------------

/// `--scene images`: loaded icons at the Dioxus card sizes, a loading placeholder and the
/// monogram fallback, plus the decoded-bytes footer. Reads fixtures, never the network.
pub fn demo_scene(s: &mut State) {
    s.screen = crate::state::Screen::Images;
    s.images.fixtures = true;
    // A path that stays "in flight" forever: the loading placeholder.
    s.images.mark_pending(LOADING);
    // A path that fails: the monogram fallback. (A miss in fixture mode fails on demand, but mark
    // it so the scene is explicit about what it is proving.)
    s.images.mark_failed(MISSING);
}

const ORANGE: &str = "icons/orange.png";
const GREEN: &str = "icons/green.png";
const BLUE: &str = "icons/blue.png";
const PURPLE: &str = "icons/purple.png";
const BALL: &str =
    "https://raw.githubusercontent.com/games-on-whales/wolf/stable/docs/images/test_ball_icon.png";
const LOADING: &str = "icons/still-loading.png";
const MISSING: &str = "icons/no-such-icon.png";

pub fn demo_view(s: &State, cx: &mut Cx<State>) -> El {
    let bg = Color {
        r: 0.055,
        g: 0.058,
        b: 0.066,
        a: 1.0,
    };
    let fg = Color::WHITE;
    let dim = Color::WHITE.alpha(0.55);
    let rule = Color::WHITE.alpha(0.08);

    let heading = |title: &'static str, sub: String| {
        col()
            .gap(2.0)
            .child(text(title).font(TextStyle::new(20.0, 600.0)).color(fg))
            .child(text(sub).font(type_::LABEL).color(dim))
    };
    let caption = |label: &'static str| text(label).font(type_::LABEL).color(dim);
    let tile = |key: &'static str, el: El, label: &'static str| {
        col().key(key).gap(8.0).child(el).child(caption(label))
    };

    let avatars = row()
        .gap(28.0)
        .child(tile(
            "avatar-orange",
            avatar(s, cx, Some(ORANGE), AVATAR, "Orange"),
            "orange.png",
        ))
        .child(tile(
            "avatar-green",
            avatar(s, cx, Some(GREEN), AVATAR, "Green"),
            "green.png",
        ))
        .child(tile(
            "avatar-blue",
            avatar(s, cx, Some(BLUE), AVATAR, "Blue"),
            "blue.png",
        ))
        .child(tile(
            "avatar-purple",
            avatar(s, cx, Some(PURPLE), AVATAR, "Purple"),
            "purple.png",
        ))
        .child(tile(
            "avatar-fallback",
            avatar(s, cx, Some(MISSING), AVATAR, "Alice"),
            "Alice · fallback",
        ));

    let covers = row()
        .gap(24.0)
        .child(tile(
            "cover-ball",
            cover(s, cx, Some(BALL), COVER, "Test Ball"),
            "Test Ball · 600×800 → cover",
        ))
        .child(tile(
            "cover-orange",
            cover(s, cx, Some(ORANGE), COVER, "Wolf UI"),
            "Wolf UI · cover",
        ))
        .child(tile(
            "cover-purple",
            cover(s, cx, Some(PURPLE), COVER, "Moonlight"),
            "Moonlight · cover",
        ));

    let states = row()
        .gap(24.0)
        .child(tile(
            "state-ready",
            avatar(s, cx, Some(GREEN), AVATAR, "Loaded"),
            "loaded",
        ))
        .child(tile(
            "state-loading",
            avatar(s, cx, Some(LOADING), AVATAR, "Loading"),
            "loading placeholder",
        ))
        .child(tile(
            "state-fallback",
            avatar(s, cx, Some(MISSING), AVATAR, "No icon"),
            "fallback monogram",
        ));

    let stats = stats(s);
    let footer = format!(
        "{} entries · {} ready · {} failed · {} decodes · {} fetches · {:.1} KiB decoded",
        stats.entries,
        stats.ready,
        stats.failed,
        stats.loads,
        stats.fetches,
        stats.decoded_bytes as f32 / 1024.0
    );

    col()
        .w_full()
        .h_full()
        .px(48.0)
        .py(28.0)
        .gap(18.0)
        .fill(bg)
        .child(
            col()
                .gap(4.0)
                .child(text("Icons & covers").font(TextStyle::new(30.0, 700.0)).color(fg))
                .child(
                    text("Profiles, apps and lobbies · Wolf API get-icon → ImageCache decode off-thread · fixtures in headless runs")
                        .font(type_::BODY)
                        .color(dim),
                ),
        )
        .child(el().h(1.0).w_full().fill(rule))
        .child(heading("Profile avatars", format!("{AVATAR:.0} pt circle · PersonaCard h-44 w-44 rounded-full")))
        .child(avatars)
        .child(heading("App covers", format!("{:.0}×{:.0} pt · AppCard aspect-[3/4] rounded-lg", COVER.0, COVER.1)))
        .child(covers)
        .child(heading("States", "while the fetch/decode runs, and when it fails".to_owned()))
        .child(states)
        .child(el().grow(1.0))
        .child(el().h(1.0).w_full().fill(rule))
        .child(
            row()
                .w_full()
                .gap(24.0)
                .child(text(footer).font(type_::MONO_CAPTION).color(dim))
                .child(el().grow(1.0))
                .child(text("fixtures/images/ · headless snapshots at 2×").font(type_::MONO_CAPTION).color(dim.alpha(0.7))),
        )
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{App, AppSpec, Env, Runtime};

    fn fixture_state() -> State {
        let mut s = State::default();
        s.images.fixtures = true;
        s
    }

    #[test]
    fn fixture_names_come_from_the_last_path_segment() {
        assert_eq!(
            fixture_name("icons/orange.png").as_deref(),
            Some("orange.png")
        );
        assert_eq!(
            fixture_name("https://raw.githubusercontent.com/games-on-whales/wolf/stable/docs/images/test_ball_icon.png").as_deref(),
            Some("test_ball_icon.png")
        );
        assert_eq!(
            fixture_name("/etc/wolf/covers/A.png?cache=1#x").as_deref(),
            Some("A.png")
        );
        assert_eq!(fixture_name("   "), None);
        assert_eq!(fixture_name("/"), None);
    }

    #[test]
    fn a_path_decodes_once_and_is_reused_for_every_view_build() {
        let s = fixture_state();
        for _ in 0..5 {
            match resolve(&s, Some(GREEN), AVATAR, 1.0) {
                Resolved::Ready(px) => assert!(px.size().0 > 0, "decoded pixels"),
                _ => panic!("fixture did not resolve"),
            }
        }
        let stats = stats(&s);
        assert_eq!(stats.entries, 1, "one cache entry for one path");
        assert_eq!(stats.ready, 1);
        assert_eq!(stats.loads, 1, "five view builds, one decode");
        assert_eq!(stats.fetches, 0, "fixtures never touch the API");
        assert!(stats.decoded_bytes > 0, "pixels are accounted for");
        assert_eq!(status(&s, GREEN), Status::Ready);
    }

    #[test]
    fn concurrent_requests_for_one_path_draw_the_placeholder_not_two_fetches() {
        let s = fixture_state();
        s.images.mark_pending(LOADING);
        for _ in 0..3 {
            assert!(matches!(
                resolve(&s, Some(LOADING), AVATAR, 1.0),
                Resolved::Pending
            ));
        }
        let stats = stats(&s);
        assert_eq!(stats.entries, 0, "still only in flight");
        assert_eq!(stats.loads, 0);
        assert_eq!(stats.fetches, 0);
        assert_eq!(status(&s, LOADING), Status::Pending);
    }

    #[test]
    fn a_missing_icon_fails_once_and_stays_failed() {
        let s = fixture_state();
        assert!(matches!(
            resolve(&s, Some(MISSING), AVATAR, 1.0),
            Resolved::Failed
        ));
        assert!(matches!(
            resolve(&s, Some(MISSING), AVATAR, 1.0),
            Resolved::Failed
        ));
        let stats = stats(&s);
        assert_eq!(stats.failed, 1);
        assert_eq!(stats.loads, 0, "nothing to decode");
        assert_eq!(status(&s, MISSING), Status::Failed);
    }

    #[test]
    fn a_missing_image_cover_is_grayed_once_per_source() {
        let s = fixture_state();
        let pixels = match resolve(&s, Some(GREEN), COVER.1, 1.0) {
            Resolved::Ready(px) => px,
            _ => panic!("green fixture did not resolve"),
        };
        let dimmed = s.images.dimmed(&pixels);
        let (w, h, rgba) = dimmed.to_rgba().expect("dimmed copy is an RGBA image");
        assert_eq!((w, h), pixels.size());
        for px in rgba.chunks_exact(4).take(64) {
            assert_eq!(px[0], px[1], "red == green (grayscale)");
            assert_eq!(px[1], px[2], "green == blue (grayscale)");
        }
        // Dioxus `brightness-40` on top of `grayscale`: the green fixture lands dark.
        assert!(rgba[1] < 60, "brightness(0.4): {}", rgba[1]);
        // A focus rebuild asks again; the cached handle is reused, not rescanned.
        let again = s.images.dimmed(&pixels);
        assert_eq!(again.signature(), dimmed.signature(), "one copy per source");
    }

    #[test]
    fn large_sources_downsample_to_the_card_size() {
        let s = fixture_state();
        // The ball cover fixture is 600×800; a 200×267 pt cover must not keep the full decode.
        let pixels = match resolve(&s, Some(BALL), COVER.1, 1.0) {
            Resolved::Ready(px) => px,
            _ => panic!("ball fixture did not resolve"),
        };
        let (w, h) = pixels.size();
        assert!(
            w <= 200 && h <= 267,
            "decoded {w}×{h} for a 200×267 pt cover"
        );
        assert!(h > 250, "still crisp: {w}×{h}");
    }

    #[test]
    fn a_larger_request_redecodes_from_kept_bytes_without_refetching() {
        let s = fixture_state();
        let _ = resolve(&s, Some(BALL), 100.0, 1.0);
        let _ = resolve(&s, Some(BALL), 267.0, 2.0);
        let stats = stats(&s);
        assert_eq!(stats.entries, 1);
        assert_eq!(stats.loads, 2, "two sizes, two decodes");
        assert_eq!(stats.fetches, 0, "the bytes were kept");
    }

    fn fallback_view(s: &State, cx: &mut Cx<State>) -> El {
        col()
            .size(200.0, 200.0)
            .child(cover(s, cx, Some(MISSING), (176.0, 176.0), "No icon"))
    }

    #[test]
    fn the_fallback_draws_the_monogram_instead_of_a_hole() {
        let mut rt = Runtime::new(
            fixture_state(),
            fallback_view,
            (200.0, 200.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        let elements = rt.elements();
        let tile = elements
            .iter()
            .find(|e| e.role == "img")
            .expect("icon element");
        assert_eq!(tile.label.as_deref(), Some("No icon"));
        assert!(tile.fill.a > 0.0, "fallback tile has a fill");
        assert!(
            elements.iter().any(|e| e.text.as_deref() == Some("N")),
            "monogram 'N' from the label"
        );
    }

    #[test]
    fn the_stats_footer_counts_each_decode_once() {
        let s = fixture_state();
        preload(&s, &[ORANGE, ORANGE, GREEN], 1.0);
        let stats = stats(&s);
        assert_eq!(stats.entries, 2);
        assert_eq!(stats.loads, 2, "the same path twice is still one decode");
        assert!(stats.decoded_bytes > 0, "decoded pixels are accounted for");
    }

    /// Prints the decoded cost of the card sizes in the report (run with `--nocapture`).
    #[test]
    fn decoded_cost_of_an_icon_and_a_cover() {
        for (label, path) in [("colour icon", ORANGE), ("600×800 cover", BALL)] {
            for scale in [1.0_f32, 2.0] {
                let s = fixture_state();
                let px = match resolve(&s, Some(path), COVER.1, scale) {
                    Resolved::Ready(px) => px,
                    _ => panic!("{path} did not resolve"),
                };
                let entry = s.images.entries.borrow();
                let Entry::Ready { image, .. } = entry.get(path).expect("entry") else {
                    panic!("not ready")
                };
                println!(
                    "{label} at {:.0} pt @{scale}x: decoded {:?} → {} bytes ({:.0} KiB) of decoded pixels, incl. mips",
                    COVER.1,
                    px.size(),
                    image.decoded_bytes(),
                    image.decoded_bytes() as f32 / 1024.0
                );
            }
        }
    }

    // -----------------------------------------------------------------------
    // Decode completion after the placeholder was drawn
    // -----------------------------------------------------------------------

    fn ball_bytes() -> Vec<u8> {
        std::fs::read(fixture_dir().join("test_ball_icon.png")).expect("ball fixture")
    }

    /// A runtime wired exactly like `main`: the image cache's decode waker is installed on the
    /// handle before `setup`, so a finished decode commits the view.
    fn runtime_with_decode_waker(view: fn(&State, &mut Cx<State>) -> El) -> Runtime<State> {
        let spec = AppSpec {
            setup: Some(setup),
            ..AppSpec::new("decode-wake", (400.0, 600.0), State::default, view)
        };
        let app = App::new(spec);
        let handle = app.handle();
        let mut rt = app
            .init(move || crate::state::initial_state(handle))
            .headless_runtime((400.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt
    }

    /// Wait for the cache's worker to decode `path` (no frames; the test thread only reads the
    /// image handle), so the wake is the one thing under test.
    fn wait_decoded(s: &State, path: &str) -> bool {
        for _ in 0..1000 {
            let done = match s.images.entries.borrow().get(path) {
                Some(Entry::Ready { image, .. }) => image.size().is_some(),
                _ => false,
            };
            if done {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        false
    }

    /// Let the app apply the queued decode-completion updates (a headless frame drains them).
    /// Returns how many completions reached the app.
    fn apply_decodes(rt: &mut Runtime<State>, expected: usize) -> usize {
        for _ in 0..200 {
            if rt.state.images.completed.get() >= expected {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
            rt.frame(1.0 / 60.0);
        }
        rt.state.images.completed.get()
    }

    fn avatar_view(s: &State, cx: &mut Cx<State>) -> El {
        col()
            .size(400.0, 600.0)
            .child(avatar(s, cx, Some(BALL), AVATAR, "Alice"))
    }

    /// The profiles avatar: the fetch lands while the screen is already settled, so the first
    /// commit that sees it still has no pixels. The decode completes afterwards; its waker must
    /// commit the view again, because a plain window wake on a resting screen only polls and the
    /// grey placeholder would stay until the user presses something.
    #[test]
    fn a_decode_that_lands_after_the_placeholder_commit_repaints_the_avatar() {
        let mut rt = runtime_with_decode_waker(avatar_view);
        let key: Arc<str> = Arc::from(BALL);
        let bytes = ball_bytes();
        let px = AVATAR.max(ICON_MAX_PT).ceil();

        // The API's apply: bytes in, decode started off-thread.
        rt.update(|s, tx| {
            s.images.finish_fetch(&key, px, Ok(bytes.clone()));
            tx.instant();
        });
        assert!(
            matches!(
                resolve(&rt.state, Some(BALL), AVATAR, 1.0),
                Resolved::Pending
            ),
            "the fetch landed, the decode has not: the view draws the placeholder"
        );
        rt.frame(1.0 / 60.0);

        assert!(wait_decoded(&rt.state, BALL), "the decoder finished");
        assert_eq!(
            rt.state.images.completed.get(),
            0,
            "no frame since the decode"
        );

        let builds = rt.state.images.resolves.get();
        assert_eq!(
            apply_decodes(&mut rt, 1),
            1,
            "the decode completion committed the view (a bare window wake would not)"
        );
        assert!(
            rt.state.images.resolves.get() > builds,
            "the completion re-ran the view instead of only repainting the placeholder"
        );
        assert!(
            matches!(
                resolve(&rt.state, Some(BALL), AVATAR, 1.0),
                Resolved::Ready(_)
            ),
            "the avatar now resolves to pixels"
        );

        // And it settles again: one commit for the decode, nothing after it.
        for i in 0..30 {
            assert!(
                !rt.frame(1.0 / 60.0),
                "frame {i}: a settled profile screen draws nothing"
            );
        }
        assert!(rt.wake_deadline().is_none(), "no idle wake is left armed");
    }

    fn apps_view(s: &State, cx: &mut Cx<State>) -> El {
        crate::screens::view(s, cx)
    }

    /// Alice's app covers: "Broken Pull" draws the remote icon with `grayscale brightness-40`
    /// (`cover_unavailable`, only computable once the decode lands) and "Steam" draws its normal
    /// `cover` from a local icon. Both had the identical race: the loading commit drew the
    /// placeholder, and the decode's plain wake never made the view rebuild, so neither cover
    /// appeared.
    #[test]
    fn a_decode_that_lands_after_the_loading_commit_repaints_the_app_covers() {
        let spec = AppSpec {
            setup: Some(setup),
            ..AppSpec::new(
                "decode-wake-covers",
                (1920.0, 1080.0),
                State::default,
                apps_view,
            )
        };
        let app = App::new(spec);
        let handle = app.handle();
        let mut rt = app
            .init(move || {
                let mut s = crate::state::initial_state(handle);
                crate::fixtures::fill(&mut s);
                s.images.fixtures = false;
                s.screen = crate::state::Screen::ProfileApps {
                    profile_id: crate::fixtures::ALICE_PROFILE_ID.to_owned(),
                };
                s
            })
            .headless_runtime((1920.0, 1080.0), Env::new(true, 1.0));
        rt.frame(0.0);

        // "Broken Pull" is the missing Docker image (remote ball icon); "Steam" is installed and
        // uses the local blue icon. Both fetches land before their decodes do.
        let remote: Arc<str> = Arc::from(BALL);
        let local: Arc<str> = Arc::from(BLUE);
        let blue = std::fs::read(fixture_dir().join("blue.png")).expect("blue fixture");
        let px = 267.0_f32;
        rt.update(|s, tx| {
            s.images.finish_fetch(&remote, px, Ok(ball_bytes()));
            s.images.finish_fetch(&local, px, Ok(blue));
            tx.instant();
        });
        rt.frame(1.0 / 60.0);
        assert!(
            rt.state.images.dimmed.borrow().is_empty(),
            "nothing to dim while the decode runs"
        );

        assert!(wait_decoded(&rt.state, BALL), "the remote decoder finished");
        assert!(wait_decoded(&rt.state, BLUE), "the local decoder finished");
        let builds = rt.state.images.resolves.get();
        let completions = apply_decodes(&mut rt, 2);
        assert!(
            completions >= 2,
            "each decode completion committed the view (a bare window wake would not); \
             got {completions}"
        );
        assert!(
            rt.state.images.resolves.get() > builds,
            "the cover view rebuilt on the completions"
        );
        // The real 1920 apps grid asks for a bigger cover than `COVER.1`, so the rebuilt view
        // upgrades both decodes. Wait for that upgrade too: a later frame may replace the entry
        // with a larger, still-pending image.
        assert!(
            wait_decoded(&rt.state, BALL) && wait_decoded(&rt.state, BLUE),
            "the upgraded cover decodes finished"
        );
        assert_eq!(
            rt.state.images.dimmed.borrow().len(),
            1,
            "the unavailable cover's grayscale+brightness copy was made"
        );
        assert!(
            matches!(
                resolve(&rt.state, Some(BLUE), COVER.1, 1.0),
                Resolved::Ready(_)
            ),
            "the installed app's cover resolves to pixels"
        );
    }

    /// The real path: bytes over the dev Wolf API socket, decoded off-thread, drawn by the view.
    /// Ignored so `cargo test` stays hermetic; run it against the running dev Wolf:
    ///
    /// ```sh
    /// WOLF_SOCKET_PATH=/tmp/sockets/wolf.sock cargo test -- --ignored live_api
    /// ```
    #[test]
    #[ignore = "needs the dev Wolf API (WOLF_SOCKET_PATH=/tmp/sockets/wolf.sock)"]
    fn live_api_icons_load_once_through_the_fetch_path() {
        use crate::state::Screen;
        use rune::{App, AppSpec};
        use std::time::Duration;

        fn live_view(s: &State, cx: &mut Cx<State>) -> El {
            col()
                .size(400.0, 600.0)
                .gap(8.0)
                .child(avatar(s, cx, Some(ORANGE), AVATAR, "Orange"))
                .child(cover(s, cx, Some(BALL), COVER, "Test Ball"))
        }

        let app = App::new(AppSpec {
            setup: Some(setup),
            ..AppSpec::new(
                "icons-live",
                (400.0, 600.0),
                || {
                    let mut s = State::default();
                    s.screen = Screen::Images;
                    s
                },
                live_view,
            )
        });
        let handle = app.handle();
        let mut rt = app
            .on_ready(move |_| crate::state::start_services(handle.clone()))
            .headless_runtime_with_on_ready((400.0, 600.0), rune::Env::new(true, 1.0));
        rt.frame(0.0); // frame 1: services start after it (on_ready -> Api)
        let mut t = 0.0;
        for _ in 0..400 {
            t += 0.02;
            rt.frame(t);
            if stats(&rt.state).ready >= 2 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        let after = stats(&rt.state);
        println!("live stats: {after:?}");
        for (path, entry) in rt.state.images.entries.borrow().iter() {
            if let Entry::Ready { image, px, .. } = entry {
                println!(
                    "  {path}: target {px}px → decoded {:?}, {} bytes",
                    image.size(),
                    image.decoded_bytes()
                );
            }
        }
        assert_eq!(after.fetches, 2, "one get-icon per path");
        assert_eq!(after.loads, 2, "one decode per path");
        assert_eq!(after.ready, 2, "both icons decoded");
        assert!(after.decoded_bytes > 0);
        assert_eq!(status(&rt.state, ORANGE), Status::Ready);
        assert_eq!(status(&rt.state, BALL), Status::Ready);

        // Idle: more frames must not refetch (and must not start anything new).
        for _ in 0..5 {
            t += 0.02;
            rt.frame(t);
        }
        let idle = stats(&rt.state);
        assert_eq!(idle.fetches, 2, "no refetch while idle");
        assert_eq!(idle.loads, 2);
    }
}
