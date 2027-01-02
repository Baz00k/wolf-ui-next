use super::fetch::{Fetched, is_gone, update_disk};
use super::*;
use crate::image_cache::{Cached, content_hash};
use crate::state::Screen;
use crate::test_support::{TV, fixture_state, focused, settle, shows_text};
use rune::{AppSpec, Env, Runtime};

const GREEN: &str = "icons/green.png";
const BLUE: &str = "icons/blue.png";
const BALL: &str =
    "https://raw.githubusercontent.com/games-on-whales/wolf/stable/docs/images/test_ball_icon.png";
const MISSING: &str = "icons/no-such-icon.png";

/// Icons come from the Wolf API, but there is none: nothing is fetched on its own.
fn api_state() -> State {
    State::default()
}

fn bytes(path: &str) -> Vec<u8> {
    std::fs::read(crate::dev::fixtures::image_file(path).expect("fixture icon")).unwrap()
}

fn cached(path: &str) -> Cached {
    let bytes = bytes(path);
    Cached {
        hash: content_hash(&bytes),
        bytes: bytes.into(),
    }
}

/// Wolf answered `path` with the bytes of the fixture icon `content`.
fn fetched(path: &str, content: &str) -> Fetched {
    Fetched::from_result(path, Ok(bytes(content)))
}

/// Wait for the cache's worker to decode `path`; no frame runs meanwhile.
fn wait_decoded(s: &State, path: &str) {
    for _ in 0..1000 {
        if matches!(
            s.images.entries.borrow().get(path),
            Some(Entry::Ready { image, .. }) if image.size().is_some()
        ) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    panic!("{path} never decoded");
}

fn ready(s: &State, path: &str) -> Option<rune::Pixels> {
    match resolve(s, Some(path), COVER.1, 1.0) {
        Resolved::Ready(pixels) => Some(pixels),
        _ => None,
    }
}

fn decoded_pixels(s: &State, path: &str) -> rune::Pixels {
    wait_decoded(s, path);
    ready(s, path).expect("a decoded icon draws")
}

fn alices_apps() -> Screen {
    Screen::ProfileApps {
        profile_id: crate::dev::fixtures::ALICE_PROFILE_ID.to_owned(),
    }
}

#[test]
fn a_path_decodes_once_and_is_reused_for_every_view_build() {
    let s = fixture_state();
    for _ in 0..5 {
        assert!(ready(&s, GREEN).is_some());
    }
    assert_eq!(s.images.loads.get(), 1, "five view builds, one decode");
}

#[test]
fn a_missing_image_cover_is_grayed_once_per_source() {
    let s = fixture_state();
    for _ in 0..3 {
        let _ = cover_unavailable(&s, Some(GREEN), COVER, "Game");
    }
    let dimmed = s.images.dimmed(GREEN, &ready(&s, GREEN).unwrap());
    let (_, _, rgba) = dimmed.to_rgba().expect("dimmed copy is an RGBA image");
    assert!(
        rgba[0] == rgba[1] && rgba[1] == rgba[2],
        "gray: {:?}",
        &rgba[..4]
    );
    assert_eq!(
        s.images.dim_evals.get(),
        1,
        "every view build reuses one grayscale pass"
    );
}

#[test]
fn large_sources_downsample_to_the_card_size() {
    // The ball cover fixture is 600×800; a 200×267 pt cover must not keep the full decode.
    let (w, h) = ready(&fixture_state(), BALL).unwrap().size();
    assert!(
        w <= 200 && (250..=267).contains(&h),
        "decoded {w}×{h} for a 200×267 pt cover"
    );
}

/// The decode targets of every ready image the production apps screen drew at `size`.
fn apps_screen_decodes(size: (f32, f32)) -> (Vec<f32>, usize) {
    let mut s = fixture_state();
    s.screen = alices_apps();
    let mut rt = Runtime::new(s, crate::root_view, size, Env::new(true, 1.0));
    settle(&mut rt);
    let mut px: Vec<f32> = rt
        .state
        .images
        .entries
        .borrow()
        .values()
        .filter_map(|e| match e {
            Entry::Ready { px, .. } => Some(*px),
            _ => None,
        })
        .collect();
    px.sort_by(f32::total_cmp);
    (px, rt.state.images.loads.get())
}

/// The UI scale zooms the 1080p layout 2x on a 4K stream; the covers decode at the pixels they
/// cover there, so 4K stays sharp.
#[test]
fn a_4k_window_decodes_covers_at_its_device_pixels() {
    let (hd, _) = apps_screen_decodes(TV);
    let (uhd, uhd_loads) = apps_screen_decodes((3840.0, 2160.0));
    // The first frame lays out twice (once at the old zoom); covers still decode once, at
    // the final size, not at 1x and again at 2x.
    assert_eq!(uhd_loads, uhd.len(), "one decode per cover at 4K");
    assert!(!hd.is_empty() && hd.len() == uhd.len(), "{hd:?} / {uhd:?}");
    for (hd, uhd) in hd.iter().zip(&uhd) {
        assert!((uhd - 2.0 * hd).abs() <= 2.0, "1080p {hd} px, 4K {uhd} px");
    }
}

#[test]
fn a_larger_redecode_keeps_drawing_the_smaller_one() {
    let s = fixture_state();
    let _ = resolve(&s, Some(BALL), 100.0, 1.0);
    for _ in 0..3 {
        assert!(
            matches!(resolve(&s, Some(BALL), 267.0, 2.0), Resolved::Ready(_)),
            "an upgrade must never flash the placeholder"
        );
    }
    assert_eq!(s.images.loads.get(), 2, "one upgrade decode");
}

#[test]
fn the_fallback_draws_the_monogram_instead_of_a_hole() {
    let mut rt = Runtime::new(
        fixture_state(),
        |s, _cx| cover(s, Some(MISSING), (176.0, 176.0), "No icon"),
        (200.0, 200.0),
        Env::new(true, 1.0),
    );
    rt.frame(0.0);
    assert!(shows_text(&rt, "N"), "the label's first letter");
}

#[test]
fn a_disk_hit_draws_the_cached_cover_and_asks_for_a_revalidation() {
    let s = api_state();
    let key: Arc<str> = Arc::from(BALL);
    s.images.inflight.borrow_mut().insert(key.clone());
    let revalidate = s.images.finish_disk_read(&key, 267.0, Some(cached(BALL)));
    assert_eq!(
        revalidate,
        Some(cached(BALL).hash),
        "a hit revalidates against the cached bytes"
    );
    assert!(
        s.images.inflight.borrow().is_empty(),
        "the revalidation does not hold the path in flight"
    );
    decoded_pixels(&s, BALL);
}

#[test]
fn a_disk_miss_leaves_the_placeholder_for_the_first_fetch() {
    let s = api_state();
    let key: Arc<str> = Arc::from(BALL);
    s.images.inflight.borrow_mut().insert(key.clone());
    assert_eq!(s.images.finish_disk_read(&key, 267.0, None), None);
    assert!(ready(&s, BALL).is_none());
    s.images
        .finish_fetch(&key, 267.0, fetched(BALL, BALL), None);
    decoded_pixels(&s, BALL);
    assert!(s.images.inflight.borrow().is_empty());
}

#[test]
fn an_unchanged_revalidation_does_no_work() {
    let s = api_state();
    let key: Arc<str> = Arc::from(BALL);
    let hash = s.images.finish_disk_read(&key, 267.0, Some(cached(BALL)));
    s.images
        .finish_fetch(&key, 267.0, fetched(BALL, BALL), hash);
    assert_eq!(s.images.loads.get(), 1, "no second decode");
}

#[test]
fn a_changed_cover_swaps_in_without_flashing_the_placeholder() {
    let s = api_state();
    let key: Arc<str> = Arc::from(BALL);
    let hash = s.images.finish_disk_read(&key, 267.0, Some(cached(BALL)));
    let stale = decoded_pixels(&s, BALL);

    // Wolf now serves different bytes for the same path.
    s.images
        .finish_fetch(&key, 267.0, fetched(BALL, BLUE), hash);
    assert!(
        ready(&s, BALL).is_some(),
        "a refresh never draws the placeholder"
    );
    let fresh = decoded_pixels(&s, BALL);
    assert_ne!(fresh.signature(), stale.signature(), "the new cover draws");
    assert!(
        matches!(
            s.images.entries.borrow().get(BALL),
            Some(Entry::Ready { previous: None, .. })
        ),
        "the old pixels are released once the swap is done"
    );
}

#[test]
fn a_removed_local_icon_drops_the_cached_copy_but_an_offline_url_keeps_it() {
    // Wolf answers 404 when it cannot download a URL too: that is not proof it is gone.
    for (path, status, gone) in [
        (BLUE, Some(404), true),
        ("/etc/wolf/covers/a.png", Some(404), true),
        (BALL, Some(404), false),
        (BLUE, Some(500), false),
        (BLUE, None, false),
    ] {
        assert_eq!(is_gone(path, status), gone, "{path} {status:?}");
    }

    for (answer, kept) in [(Fetched::Gone, false), (Fetched::Failed, true)] {
        let s = api_state();
        let key: Arc<str> = Arc::from(BLUE);
        let hash = s.images.finish_disk_read(&key, 267.0, Some(cached(BLUE)));
        decoded_pixels(&s, BLUE);
        s.images.finish_fetch(&key, 267.0, answer, hash);
        assert_eq!(ready(&s, BLUE).is_some(), kept);
    }
}

#[test]
fn the_disk_follows_what_wolf_answered() {
    let dir = std::env::temp_dir().join(format!("wolf-ui-images-disk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let disk = DiskCache::new(dir.clone(), crate::image_cache::MAX_BYTES);
    let stored = || disk.read(BLUE).map(|hit| hit.hash);
    let (ball, blue) = (cached(BALL).hash, cached(BLUE).hash);

    update_disk(&disk, BLUE, &fetched(BLUE, BALL), None);
    assert_eq!(stored(), Some(ball), "a first load stores the bytes");

    // A revalidation with the same bytes writes nothing.
    let file = std::fs::read_dir(&dir)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    std::fs::File::options()
        .write(true)
        .open(&file)
        .unwrap()
        .set_modified(old)
        .unwrap();
    update_disk(&disk, BLUE, &fetched(BLUE, BALL), Some(ball));
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        old,
        "an unchanged cover is not rewritten"
    );

    update_disk(&disk, BLUE, &fetched(BLUE, BLUE), Some(ball));
    assert_eq!(stored(), Some(blue), "changed bytes replace the entry");
    update_disk(&disk, BLUE, &Fetched::Failed, Some(blue));
    assert_eq!(stored(), Some(blue), "offline keeps the cached copy");
    update_disk(&disk, BLUE, &Fetched::Gone, Some(blue));
    assert_eq!(stored(), None, "a deleted icon is forgotten");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The fetch lands on a settled screen, so the commit that sees it still has no pixels. The
/// decode's waker must commit the view again: a plain window wake on a resting screen only polls,
/// and the placeholder would stay until the player presses something. Alice's library draws one
/// cover as it is ("Steam") and one dimmed ("Broken Pull", its image not installed).
#[test]
fn a_decode_that_lands_on_a_settled_screen_repaints_its_covers() {
    let app = crate::app(AppSpec {
        setup: Some(setup),
        ..crate::spec(TV, State::default)
    });
    let handle = app.handle();
    let mut rt = app
        .init(move || {
            let mut s = crate::state::initial_state(handle);
            crate::dev::fixtures::fill(&mut s);
            s.domain.pulls = Default::default();
            s.screen = alices_apps();
            s
        })
        .headless_runtime(TV, Env::new(true, 1.0));
    // `setup` turns fixtures on for headless runs; these icons come over the (absent) API.
    rt.state.images.fixtures = false;
    rt.state.images.entries.borrow_mut().clear();
    settle(&mut rt);
    let focus = focused(&rt);
    assert!(focus.is_some());

    rt.update(|s, tx| {
        for path in [BALL, BLUE] {
            s.images
                .finish_fetch(&Arc::from(path), 267.0, fetched(path, path), None);
        }
        tx.instant();
    });
    rt.frame(1.0 / 60.0);
    wait_decoded(&rt.state, BALL);
    wait_decoded(&rt.state, BLUE);

    // Nothing but the decodes' own commits runs from here on. The grid asks for bigger covers
    // than the fetch decoded, so each upgrades once more.
    let builds = rt.state.focus.commits();
    let mut quiet = 0;
    for _ in 0..1000 {
        quiet = if rt.frame(1.0 / 60.0) { 0 } else { quiet + 1 };
        if quiet > 30 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(quiet > 30, "it settles again");
    assert!(
        rt.state.focus.commits() > builds,
        "the decodes committed the view"
    );
    assert_eq!(
        rt.state.images.dimmed.borrow().len(),
        1,
        "so the unavailable cover drew its pixels"
    );
    assert_eq!(focused(&rt), focus, "and focus stayed where it was");
}
