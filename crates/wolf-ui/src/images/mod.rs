//! Icon / cover image loading from the Wolf API with caching.
//!
//! A path (a relative icon path or an absolute http(s) URL) is turned into bytes by
//! `wolf_api::utils().icon(path)` and decoded into drawable pixels, at the size it will be drawn.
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
//!   content-addressed, so two paths that return the same bytes share one decode. While a
//!   re-decode runs, the entry keeps drawing its previous pixels: no placeholder flash.
//! - Bytes persist across sessions in [`crate::image_cache`] (Wolf's per-client app state mount,
//!   see that module for where, how to turn it off, and the size cap). The first request for a
//!   path reads the disk off the UI thread; a hit decodes and draws without the network, then one
//!   background `get-icon` per path and process revalidates it (Wolf sends no ETag or
//!   Last-Modified, so the check is the bytes' BLAKE3 hash). Unchanged: nothing else happens.
//!   Changed: the new bytes decode while the cached image stays drawn, then swap in, and the disk
//!   entry is replaced. Gone (404 for a local icon path): the entry is dropped and the monogram
//!   shows. A 404 for a URL keeps the cached copy, because Wolf answers 404 when it is offline.
//! - Headless dev runs (`--scene`, tests) have no API: `ImagesState::fixtures` reads
//!   `fixtures/images/<file name of path>` instead, and waits for the decode so a snapshot is
//!   deterministic. Release builds have no fixture mode.
//! - A missing icon, an API error, a corrupt payload, or an empty path renders the fallback: a
//!   monogram tile in the element's size, never a blank hole.
//! - Nothing polls. A resting window costs zero frames; it keeps the decoded pixels (~277 KiB per
//!   200×266 icon, mips included) and drops its atlas pages as Rune normally does.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rune::{AppHandle, Color, El, Image, ImageCache, SurfaceFit, TextStyle, Waker, el, text};

use crate::image_cache::DiskCache;
use crate::state::State;

mod fetch;

#[cfg(test)]
pub use fetch::finish_fetch_for_test;

/// Profile avatar diameter in points (a circle).
pub const AVATAR: f32 = 176.0;
/// App cover card size in points (3:4, one grid column).
pub const COVER: (f32, f32) = (200.0, 267.0);
/// Corner radius of a cover card.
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

/// A cached grayscale + dim copy, tagged with the source decode it was made from so a later
/// decode of the same path is recognised as a different source.
struct Dimmed {
    signature: (u64, u64),
    pixels: rune::Pixels,
}

/// One icon path's cache entry.
enum Entry {
    /// Bytes are in the decoder (or decoded). `px` is the target device-pixel size the image was
    /// loaded at; `bytes` are kept so a later, larger request can re-decode without the network.
    Ready {
        image: Image,
        px: f32,
        bytes: Arc<[u8]>,
        /// What this entry drew before `image` was swapped in (a larger re-decode, or a refreshed
        /// cover). Drawn until `image` has decoded, then dropped, so a swap never flashes the
        /// placeholder.
        previous: Option<rune::Pixels>,
    },
    /// The fetch or decode failed; draw the monogram from now on and never ask again.
    Failed,
}

/// Everything the images feature owns. Add one field (`State::images`).
#[derive(Default)]
pub struct ImagesState {
    /// Read icons from `fixtures/images/` instead of the Wolf API (headless scenes and tests).
    /// `setup` turns this on for `rune::is_headless()` runs; a scene may set it earlier.
    #[cfg(any(test, feature = "dev-scenes"))]
    pub fixtures: bool,
    /// Waker for the lazily created [`ImageCache`]; `setup` installs Rune's window waker.
    waker: Option<Waker>,
    cache: OnceCell<ImageCache>,
    entries: RefCell<HashMap<Arc<str>, Entry>>,
    /// Paths with a disk read or fetch in flight, so concurrent `view` builds do not spawn twice.
    inflight: RefCell<HashSet<Arc<str>>>,
    /// The persistent byte cache, resolved from the environment on the first API fetch (`None`:
    /// turned off). Never used in fixture mode.
    disk: OnceCell<Option<Arc<DiskCache>>>,
    /// Grayscale + dim variants for app cards whose image is not installed. One entry per source
    /// path and decode (the stored signature tells them apart): a focus rebuild reuses it, and a
    /// re-decode of the same path replaces it instead of leaking the old copy.
    dimmed: RefCell<HashMap<Arc<str>, Dimmed>>,
    /// Times the grayscale pixel loop actually ran. Proof for the "once per source" test.
    #[cfg(test)]
    dim_evals: Cell<usize>,
    /// Decodes handed to `ImageCache` (fixture or API bytes). Proof for the dedupe tests.
    loads: Cell<usize>,
    /// API icon fetches started (misses and revalidations). Proof for the dedupe tests.
    fetches: Cell<usize>,
    /// Paths drawn from the persistent cache.
    disk_hits: Cell<usize>,
    /// Cached paths whose bytes changed in Wolf and were swapped in.
    refreshed: Cell<usize>,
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

    fn disk(&self) -> Option<Arc<DiskCache>> {
        self.disk
            .get_or_init(|| DiskCache::from_env().map(Arc::new))
            .clone()
    }

    #[cfg(any(test, feature = "dev-scenes"))]
    pub(crate) fn mark_pending(&self, path: &str) {
        self.inflight.borrow_mut().insert(Arc::from(path));
    }

    #[cfg(any(test, feature = "dev-scenes"))]
    pub(crate) fn mark_failed(&self, path: &str) {
        self.set_entry(Arc::from(path), Entry::Failed);
    }

    /// Replace a path's entry. Any dimmed variant computed from the old one is dropped, so a
    /// cached grayscale copy can never outlive the decode (or failure) it came from.
    fn set_entry(&self, key: Arc<str>, entry: Entry) {
        self.dimmed.borrow_mut().remove(&*key);
        self.entries.borrow_mut().insert(key, entry);
    }
}

/// `AppSpec::setup`: create the decode waker and pick fixture mode. Runs before the first `view`.
pub fn setup(s: &mut State, waker: Waker) {
    // A scene that ran first may have asked for fixtures explicitly; never turn that back off.
    #[cfg(any(test, feature = "dev-scenes"))]
    {
        s.images.fixtures |= rune::is_headless();
    }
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

/// Snapshot of the cache cost, for the `images` scene's footer and tests.
#[cfg(any(test, feature = "dev-scenes"))]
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
    /// Paths drawn from the persistent cache.
    pub disk_hits: usize,
    /// Cached paths whose bytes changed in Wolf and were swapped in.
    pub refreshed: usize,
}

#[cfg(any(test, feature = "dev-scenes"))]
pub fn stats(s: &State) -> Stats {
    let entries = s.images.entries.borrow();
    let mut stats = Stats {
        entries: entries.len(),
        loads: s.images.loads.get(),
        fetches: s.images.fetches.get(),
        completed: s.images.completed.get(),
        disk_hits: s.images.disk_hits.get(),
        refreshed: s.images.refreshed.get(),
        ..Stats::default()
    };
    let mut seen = HashSet::new();
    for entry in entries.values() {
        match entry {
            Entry::Failed => stats.failed += 1,
            Entry::Ready {
                image, previous, ..
            } => {
                // An entry swapping in a new decode still draws its previous pixels.
                if image.size().is_some() || previous.is_some() {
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
/// device pixels per point (`UiZoom::device_scale`). In fixture mode this loads and decodes
/// synchronously, so a headless scene is complete before its first frame. In API mode it starts
/// each fetch exactly once.
#[cfg(test)]
fn preload(s: &State, paths: &[&str], scale: f32) {
    for path in paths {
        let _ = resolve(s, Some(path), AVATAR.max(COVER.1), scale);
    }
}

/// Draws an icon or cover at `size` points with 8 pt corners.
///
/// Image while loading, monogram when the icon is missing or broken. `label` is the
/// accessibility name (the profile or app title).
pub fn icon(s: &State, path: Option<&str>, size: (f32, f32), label: &str) -> El {
    tile(s, path, size, label, COVER_RADIUS)
}

/// A round profile avatar, `diameter` points across.
pub fn avatar(s: &State, path: Option<&str>, diameter: f32, label: &str) -> El {
    tile(s, path, (diameter, diameter), label, diameter * 0.5)
}

/// An app cover (3:4, rounded corners), cover-fit.
pub fn cover(s: &State, path: Option<&str>, size: (f32, f32), label: &str) -> El {
    icon(s, path, size, label)
}

/// An app cover for an app whose Docker image is not installed, drawn grayscale and dimmed. The
/// filter runs once per source image and is cached; a focus or hover rebuild reuses the same
/// handle.
pub fn cover_unavailable(s: &State, path: Option<&str>, size: (f32, f32), label: &str) -> El {
    let (w, h) = size;
    let path = path.map(str::trim).filter(|p| !p.is_empty());
    // One resolve for the frame: the placeholder/monogram path must not ask a second time.
    let resolved = resolve(s, path, w.max(h), s.zoom.device_scale());
    match (path, resolved) {
        (Some(path), Resolved::Ready(pixels)) => el()
            .size(w, h)
            .radius(COVER_RADIUS)
            .role("img")
            .label(label)
            .pixels_fit(&s.images.dimmed(path, &pixels), SurfaceFit::Fill),
        // Loading and failure draw the ordinary placeholder / monogram.
        (_, resolved) => tile_resolved(resolved, path, size, label, COVER_RADIUS),
    }
}

impl ImagesState {
    /// The `grayscale(1) brightness(0.4)` copy of `pixels`, computed once per source decode.
    ///
    /// Keyed by path and tagged with the source signature: a focus or hover rebuild reuses the
    /// cached handle, while a re-decode of the same path replaces it. It stays on the UI thread
    /// only because Rune hands us decoded mips (no transform hook in its decode path); doing it
    /// once per source, rather than once per frame, is what keeps that cost off repeated rebuilds.
    fn dimmed(&self, path: &str, pixels: &rune::Pixels) -> rune::Pixels {
        let signature = pixels.signature();
        if let Some(cached) = self.dimmed.borrow().get(path)
            && cached.signature == signature
        {
            return cached.pixels.clone();
        }
        let Some((width, height, mut rgba)) = pixels.to_rgba() else {
            return pixels.clone();
        };
        #[cfg(test)]
        self.dim_evals.set(self.dim_evals.get() + 1);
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
        self.dimmed.borrow_mut().insert(
            Arc::from(path),
            Dimmed {
                signature,
                pixels: dimmed.clone(),
            },
        );
        dimmed
    }
}

fn tile(s: &State, path: Option<&str>, size: (f32, f32), label: &str, radius: f32) -> El {
    let (w, h) = size;
    let resolved = resolve(s, path, w.max(h), s.zoom.device_scale());
    tile_resolved(resolved, path, size, label, radius)
}

/// Draw an already resolved icon. Shared so callers that resolved once (like
/// [`cover_unavailable`]) can reuse the result instead of asking again.
fn tile_resolved(
    resolved: Resolved,
    path: Option<&str>,
    size: (f32, f32),
    label: &str,
    radius: f32,
) -> El {
    let (w, h) = size;
    let box_el = el().size(w, h).radius(radius).role("img").label(label);
    match resolved {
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
    path.and_then(icon_file_name)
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
        let mut entries = s.images.entries.borrow_mut();
        match entries.get_mut(&key) {
            Some(Entry::Failed) => Hit::Failed,
            Some(Entry::Ready {
                image,
                px: have,
                bytes,
                previous,
            }) => {
                if image.size().is_some() {
                    // The swap is done: stop holding the pixels drawn before it.
                    *previous = None;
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
                } else if let Some(previous) = previous {
                    Hit::Ready(previous.clone())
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
            s.images.set_entry(key, Entry::Failed);
            Resolved::Failed
        }
        Hit::Upgrade { bytes, px, keep } => {
            let image = s.images.load(bytes.clone(), px);
            s.images.set_entry(
                key,
                Entry::Ready {
                    image,
                    px,
                    bytes,
                    previous: Some(keep.clone()),
                },
            );
            // Draw the smaller decode rather than a hole until the larger one lands; the decode
            // waker repaints.
            Resolved::Ready(keep)
        }
        Hit::Miss => {
            if s.images.inflight.borrow().contains(&key) {
                return Resolved::Pending;
            }
            #[cfg(any(test, feature = "dev-scenes"))]
            if s.images.fixtures {
                return match load_fixture(s, &key, px) {
                    Some(image) => Resolved::Ready(image),
                    None => {
                        s.images.set_entry(key, Entry::Failed);
                        Resolved::Failed
                    }
                };
            }
            if let Some(api) = &s.api {
                match s.images.disk() {
                    Some(disk) => {
                        s.images.inflight.borrow_mut().insert(key.clone());
                        fetch::spawn_disk_read(api, disk, key, px);
                    }
                    None => s.images.start_fetch(api, key, px, None),
                }
                Resolved::Pending
            } else {
                // Services have not started yet: the placeholder until the first fetch.
                Resolved::Pending
            }
        }
    }
}

/// Load a fixture for `path` and decode it before returning (headless only, so the snapshot is
/// deterministic). Returns the drawable pixels on success.
#[cfg(any(test, feature = "dev-scenes"))]
fn load_fixture(s: &State, path: &str, px: f32) -> Option<rune::Pixels> {
    let bytes: Arc<[u8]> = std::fs::read(crate::dev::fixtures::image_file(path)?)
        .ok()?
        .into();
    let image = s.images.load(bytes.clone(), px);
    // Headless runs have no frame to wait for; block on the decode so `--snap` sees the icon.
    if image.wait().is_err() {
        return None;
    }
    let pixels = image.pixels().clone();
    s.images.set_entry(
        Arc::from(path),
        Entry::Ready {
            image,
            px,
            bytes,
            previous: None,
        },
    );
    Some(pixels)
}

/// An icon path's file name: the last path segment, sanitized. `/etc/wolf/covers/A.png`,
/// `icons/blue.png` and `https://…/test_ball_icon.png?x=1` map to `A.png`, `blue.png`,
/// `test_ball_icon.png`. The fallback monogram and the fixture images both key on it.
pub fn icon_file_name(path: &str) -> Option<String> {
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

#[cfg(test)]
mod tests;
