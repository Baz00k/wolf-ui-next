use super::fetch::{Fetched, is_gone, update_disk};
use super::*;
use crate::image_cache::{Cached, content_hash};
use rune::{App, AppSpec, Cx, Env, Runtime, col};

const ORANGE: &str = "icons/orange.png";
const GREEN: &str = "icons/green.png";
const BLUE: &str = "icons/blue.png";
const BALL: &str =
    "https://raw.githubusercontent.com/games-on-whales/wolf/stable/docs/images/test_ball_icon.png";
const LOADING: &str = "icons/still-loading.png";
const MISSING: &str = "icons/no-such-icon.png";

fn fixture_state() -> State {
    let mut s = State::default();
    s.images.fixtures = true;
    s
}

#[test]
fn fixture_names_come_from_the_last_path_segment() {
    assert_eq!(
        icon_file_name("icons/orange.png").as_deref(),
        Some("orange.png")
    );
    assert_eq!(
        icon_file_name("https://raw.githubusercontent.com/games-on-whales/wolf/stable/docs/images/test_ball_icon.png").as_deref(),
        Some("test_ball_icon.png")
    );
    assert_eq!(
        icon_file_name("/etc/wolf/covers/A.png?cache=1#x").as_deref(),
        Some("A.png")
    );
    assert_eq!(icon_file_name("   "), None);
    assert_eq!(icon_file_name("/"), None);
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
    let dimmed = s.images.dimmed(GREEN, &pixels);
    let (w, h, rgba) = dimmed.to_rgba().expect("dimmed copy is an RGBA image");
    assert_eq!((w, h), pixels.size());
    for px in rgba.as_chunks::<4>().0.iter().take(64) {
        assert_eq!(px[0], px[1], "red == green (grayscale)");
        assert_eq!(px[1], px[2], "green == blue (grayscale)");
    }
    // Grayscale then brightness(0.4): the green fixture lands dark.
    assert!(rgba[1] < 60, "brightness(0.4): {}", rgba[1]);
    // A focus rebuild asks again; the cached handle is reused, not rescanned.
    let again = s.images.dimmed(GREEN, &pixels);
    assert_eq!(again.signature(), dimmed.signature(), "one copy per source");
}

#[test]
fn the_same_unavailable_cover_dims_its_pixels_once() {
    let s = fixture_state();
    // Three view builds of the same card: resolve once per frame, but the grayscale loop runs
    // only for the first one.
    for _ in 0..3 {
        let _ = cover_unavailable(&s, Some(GREEN), COVER, "Game");
    }
    let evals = s.images.dim_evals.get();
    println!("3 cover builds -> {evals} dim pass(es)");
    assert_eq!(evals, 1, "one grayscale pass per source, not per rebuild");
}

#[test]
fn replacing_or_evicting_a_cover_drops_its_dimmed_variant() {
    let s = fixture_state();
    let _ = cover_unavailable(&s, Some(GREEN), COVER, "Game");
    assert_eq!(s.images.dimmed.borrow().len(), 1, "variant cached");

    let key: Arc<str> = Arc::from(GREEN);
    let green = std::fs::read(crate::dev::fixtures::image_file(GREEN).expect("green fixture"))
        .expect("green bytes");
    // Wolf now serves different bytes for the same path: the old decode is replaced, and its
    // grayscale copy goes with it before the new pixels are drawn.
    s.images.finish_fetch(
        &key,
        267.0,
        fetched(GREEN, blue_bytes()),
        Some(content_hash(&green)),
    );
    assert!(
        s.images.dimmed.borrow().is_empty(),
        "a replaced source evicts its dimmed variant"
    );

    // Drawing the still-pending swap re-creates one variant; a gone icon then evicts it too.
    let _ = cover_unavailable(&s, Some(GREEN), COVER, "Game");
    assert_eq!(s.images.dimmed.borrow().len(), 1);
    s.images.finish_fetch(
        &key,
        267.0,
        Fetched::Gone,
        Some(content_hash(&blue_bytes())),
    );
    assert!(
        s.images.dimmed.borrow().is_empty(),
        "an evicted source entry drops its dimmed variant"
    );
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

/// The decode targets of every ready image the production apps screen drew at `size`.
fn apps_screen_decodes(size: (f32, f32)) -> (f32, Vec<f32>, usize) {
    let spec = AppSpec::new(
        "decode-scale",
        size,
        || {
            let mut s = fixture_state();
            crate::dev::fixtures::fill(&mut s);
            s.screen = crate::state::Screen::ProfileApps {
                profile_id: crate::dev::fixtures::ALICE_PROFILE_ID.to_owned(),
            };
            s
        },
        crate::root_view,
    );
    let mut rt = App::new(spec).headless_runtime(size, Env::new(true, 1.0));
    for _ in 0..10 {
        rt.frame(1.0 / 60.0);
    }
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
    (rt.zoom(), px, stats(&rt.state).loads)
}

#[test]
fn a_4k_window_decodes_covers_at_its_device_pixels() {
    // The UI scale zooms the 1080p layout 2x on a 4K stream; the covers decode at the pixels
    // they cover there, not at their design-point size, so 4K stays sharp.
    let (hd_zoom, hd, _) = apps_screen_decodes((1920.0, 1080.0));
    let (uhd_zoom, uhd, uhd_loads) = apps_screen_decodes((3840.0, 2160.0));
    assert_eq!((hd_zoom, uhd_zoom), (1.0, 2.0));
    // The first frame lays out twice (once at the old zoom); covers still decode once, at
    // the final size, not at 1x and again at 2x.
    assert_eq!(uhd_loads, uhd.len(), "one decode per cover at 4K");
    assert!(!hd.is_empty() && hd.len() == uhd.len(), "{hd:?} / {uhd:?}");
    for (hd, uhd) in hd.iter().zip(&uhd) {
        assert!((uhd - 2.0 * hd).abs() <= 2.0, "1080p {hd} px, 4K {uhd} px");
    }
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

fn fallback_view(s: &State, _cx: &mut Cx<State>) -> El {
    col()
        .size(200.0, 200.0)
        .child(cover(s, Some(MISSING), (176.0, 176.0), "No icon"))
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

// -----------------------------------------------------------------------
// Decode completion after the placeholder was drawn
// -----------------------------------------------------------------------

fn ball_bytes() -> Vec<u8> {
    std::fs::read(crate::dev::fixtures::image_dir().join("test_ball_icon.png"))
        .expect("ball fixture")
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

// -----------------------------------------------------------------------
// Persistent cache: hit, miss, revalidation, swaps without a placeholder flash
// -----------------------------------------------------------------------

fn cached(bytes: &[u8]) -> Cached {
    Cached {
        bytes: bytes.into(),
        hash: content_hash(bytes),
    }
}

fn fetched(path: &str, bytes: Vec<u8>) -> Fetched {
    Fetched::from_result(path, Ok(bytes))
}

fn decoded_pixels(s: &State, path: &str) -> rune::Pixels {
    assert!(wait_decoded(s, path), "{path} decoded");
    match resolve(s, Some(path), COVER.1, 1.0) {
        Resolved::Ready(pixels) => pixels,
        _ => panic!("{path} is not drawable"),
    }
}

fn blue_bytes() -> Vec<u8> {
    std::fs::read(crate::dev::fixtures::image_dir().join("blue.png")).expect("blue fixture")
}

fn api_state() -> State {
    // API mode (not fixtures) without a live API: nothing is fetched on its own.
    State::default()
}

#[test]
fn a_disk_hit_draws_the_cached_cover_and_asks_for_a_revalidation() {
    let s = api_state();
    let key: Arc<str> = Arc::from(BALL);
    s.images.mark_pending(BALL);
    let ball = ball_bytes();
    let revalidate = s.images.finish_disk_read(&key, 267.0, Some(cached(&ball)));
    assert_eq!(
        revalidate,
        Some(content_hash(&ball)),
        "a hit revalidates against the cached bytes"
    );
    assert!(
        s.images.inflight.borrow().is_empty(),
        "the revalidation does not hold the path in flight"
    );
    let pixels = decoded_pixels(&s, BALL);
    assert!(pixels.size().0 > 0);
    let stats = stats(&s);
    assert_eq!(stats.disk_hits, 1);
    assert_eq!(stats.loads, 1, "one decode from the cached bytes");
    assert_eq!(stats.fetches, 0, "drawn without the network");
}

#[test]
fn a_disk_miss_leaves_the_placeholder_for_the_first_fetch() {
    let s = api_state();
    let key: Arc<str> = Arc::from(BALL);
    s.images.mark_pending(BALL);
    assert_eq!(s.images.finish_disk_read(&key, 267.0, None), None);
    assert!(matches!(
        resolve(&s, Some(BALL), COVER.1, 1.0),
        Resolved::Pending
    ));
    assert_eq!(stats(&s).disk_hits, 0);
    // The first fetch lands: decoded and drawn like any cache miss.
    s.images
        .finish_fetch(&key, 267.0, fetched(BALL, ball_bytes()), None);
    let _ = decoded_pixels(&s, BALL);
    assert!(s.images.inflight.borrow().is_empty());
}

#[test]
fn an_unchanged_revalidation_does_no_work() {
    let s = api_state();
    let key: Arc<str> = Arc::from(BALL);
    let ball = ball_bytes();
    s.images.finish_disk_read(&key, 267.0, Some(cached(&ball)));
    let before = decoded_pixels(&s, BALL);
    s.images.finish_fetch(
        &key,
        267.0,
        fetched(BALL, ball),
        Some(content_hash(&ball_bytes())),
    );
    let after = decoded_pixels(&s, BALL);
    assert_eq!(after.signature(), before.signature(), "same pixels");
    let stats = stats(&s);
    assert_eq!(stats.loads, 1, "no second decode");
    assert_eq!(stats.refreshed, 0);
}

#[test]
fn a_changed_cover_swaps_in_without_flashing_the_placeholder() {
    let s = api_state();
    let key: Arc<str> = Arc::from(BALL);
    let ball = ball_bytes();
    s.images.finish_disk_read(&key, 267.0, Some(cached(&ball)));
    let stale = decoded_pixels(&s, BALL);

    // Wolf now serves different bytes for the same path.
    s.images.finish_fetch(
        &key,
        267.0,
        fetched(BALL, blue_bytes()),
        Some(content_hash(&ball)),
    );
    // Until the new decode lands, every view build keeps drawing the cached cover.
    match resolve(&s, Some(BALL), COVER.1, 1.0) {
        Resolved::Ready(pixels) => {
            let decoded = matches!(
                s.images.entries.borrow().get(BALL),
                Some(Entry::Ready { image, .. }) if image.size().is_some()
            );
            if !decoded {
                assert_eq!(pixels.signature(), stale.signature(), "old cover kept");
            }
        }
        _ => panic!("a refresh must never draw the placeholder"),
    }
    let fresh = decoded_pixels(&s, BALL);
    assert_ne!(
        fresh.signature(),
        stale.signature(),
        "the new cover is drawn"
    );
    assert!(
        matches!(
            s.images.entries.borrow().get(BALL),
            Some(Entry::Ready { previous: None, .. })
        ),
        "the old pixels are released once the swap is done"
    );
    let stats = stats(&s);
    assert_eq!(stats.refreshed, 1);
    assert_eq!(stats.loads, 2);
}

#[test]
fn a_removed_local_icon_drops_the_cached_copy_but_an_offline_url_keeps_it() {
    assert!(is_gone(BLUE, Some(404)));
    assert!(is_gone("/etc/wolf/covers/a.png", Some(404)));
    // Wolf answers 404 when it cannot download a URL too: that is not proof it is gone.
    assert!(!is_gone(BALL, Some(404)));
    assert!(!is_gone(BLUE, Some(500)));
    assert!(!is_gone(BLUE, None), "a transport error is not a 404");
    let gone = |path: &str| {
        if is_gone(path, Some(404)) {
            Fetched::Gone
        } else {
            Fetched::Failed
        }
    };

    let s = api_state();
    let blue: Arc<str> = Arc::from(BLUE);
    let ball: Arc<str> = Arc::from(BALL);
    let blue_hash = content_hash(&blue_bytes());
    let ball_hash = content_hash(&ball_bytes());
    s.images
        .finish_disk_read(&blue, 267.0, Some(cached(&blue_bytes())));
    s.images
        .finish_disk_read(&ball, 267.0, Some(cached(&ball_bytes())));
    let _ = decoded_pixels(&s, BLUE);
    let _ = decoded_pixels(&s, BALL);

    s.images
        .finish_fetch(&blue, 267.0, gone(BLUE), Some(blue_hash));
    s.images
        .finish_fetch(&ball, 267.0, gone(BALL), Some(ball_hash));
    assert!(
        matches!(resolve(&s, Some(BLUE), COVER.1, 1.0), Resolved::Failed),
        "a deleted local icon shows the monogram"
    );
    assert!(
        matches!(resolve(&s, Some(BALL), COVER.1, 1.0), Resolved::Ready(_)),
        "an unreachable URL keeps its cached cover"
    );
}

#[test]
fn the_disk_follows_what_wolf_answered() {
    let dir = std::env::temp_dir().join(format!("wolf-ui-images-disk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let disk = DiskCache::new(dir.clone(), crate::image_cache::MAX_BYTES);
    let ball = ball_bytes();
    let blue = blue_bytes();

    // A first load stores the bytes.
    update_disk(&disk, BLUE, &fetched(BLUE, ball.clone()), None);
    assert_eq!(&*disk.read(BLUE).expect("stored").bytes, &ball[..]);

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
    update_disk(
        &disk,
        BLUE,
        &fetched(BLUE, ball.clone()),
        Some(content_hash(&ball)),
    );
    assert_eq!(
        std::fs::metadata(&file).unwrap().modified().unwrap(),
        old,
        "an unchanged cover is not rewritten"
    );

    // Changed bytes replace the entry; a failure keeps it; a gone icon removes it.
    update_disk(
        &disk,
        BLUE,
        &fetched(BLUE, blue.clone()),
        Some(content_hash(&ball)),
    );
    assert_eq!(&*disk.read(BLUE).unwrap().bytes, &blue[..]);
    update_disk(&disk, BLUE, &Fetched::Failed, Some(content_hash(&blue)));
    assert!(disk.read(BLUE).is_some(), "offline keeps the cached copy");
    update_disk(&disk, BLUE, &Fetched::Gone, Some(content_hash(&blue)));
    assert!(disk.read(BLUE).is_none(), "a deleted icon is forgotten");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn fixture_mode_never_touches_the_disk_cache() {
    let s = fixture_state();
    let _ = resolve(&s, Some(GREEN), AVATAR, 1.0);
    assert!(
        s.images.disk.get().is_none(),
        "the cache is not even resolved"
    );
}

#[test]
fn a_larger_redecode_keeps_drawing_the_smaller_one() {
    let s = fixture_state();
    let _ = resolve(&s, Some(BALL), 100.0, 1.0);
    // A bigger slot asks again: the re-decode starts, and until it lands every build draws
    // the smaller decode instead of the placeholder.
    for _ in 0..3 {
        assert!(
            matches!(resolve(&s, Some(BALL), 267.0, 2.0), Resolved::Ready(_)),
            "an upgrade must never flash the placeholder"
        );
    }
    assert_eq!(stats(&s).loads, 2, "one upgrade decode");
}

fn avatar_view(s: &State, _cx: &mut Cx<State>) -> El {
    col()
        .size(400.0, 600.0)
        .child(avatar(s, Some(BALL), AVATAR, "Alice"))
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
        s.images.finish_fetch(
            &key,
            px,
            Fetched::from_result(BALL, Ok(bytes.clone())),
            None,
        );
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
    crate::root_view(s, cx)
}

/// Alice's app covers: "Broken Pull" draws the remote icon dimmed (`cover_unavailable`, only
/// computable once the decode lands) and "Steam" draws its normal `cover` from a local icon. Both
/// hit the same race: the loading commit draws the placeholder, and only the decode's waker makes
/// the view rebuild once the pixels arrive.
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
            crate::dev::fixtures::fill(&mut s);
            s.images.fixtures = false;
            s.screen = crate::state::Screen::ProfileApps {
                profile_id: crate::dev::fixtures::ALICE_PROFILE_ID.to_owned(),
            };
            s
        })
        .headless_runtime((1920.0, 1080.0), Env::new(true, 1.0));
    rt.frame(0.0);

    // "Broken Pull" is the missing Docker image (remote ball icon); "Steam" is installed and
    // uses the local blue icon. Both fetches land before their decodes do.
    let remote: Arc<str> = Arc::from(BALL);
    let local: Arc<str> = Arc::from(BLUE);
    let blue =
        std::fs::read(crate::dev::fixtures::image_dir().join("blue.png")).expect("blue fixture");
    let px = 267.0_f32;
    rt.update(|s, tx| {
        s.images.finish_fetch(
            &remote,
            px,
            Fetched::from_result(BALL, Ok(ball_bytes())),
            None,
        );
        s.images
            .finish_fetch(&local, px, Fetched::from_result(BLUE, Ok(blue)), None);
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
    use rune::{App, AppSpec};
    use std::time::Duration;

    fn live_view(s: &State, _cx: &mut Cx<State>) -> El {
        col()
            .size(400.0, 600.0)
            .gap(8.0)
            .child(avatar(s, Some(ORANGE), AVATAR, "Orange"))
            .child(cover(s, Some(BALL), COVER, "Test Ball"))
    }

    let app = App::new(AppSpec {
        setup: Some(setup),
        ..AppSpec::new("icons-live", (400.0, 600.0), State::default, live_view)
    });
    let handle = app.handle();
    let mut rt = app
        .on_ready(crate::state::on_ready(handle))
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
