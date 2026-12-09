use super::*;

#[test]
fn expired_toasts_are_dropped_and_the_rest_stay() {
    let mut toasts = Toasts::default();
    let mut tx = Tx::default();
    let a = toasts.push(&mut tx, ToastKind::Info, "Saved", None);
    let b = toasts.push(
        &mut tx,
        ToastKind::Error,
        "Failed",
        Some("Try again".into()),
    );
    // Arm both at t=0 with the 5 s default.
    for item in &mut toasts.items {
        item.deadline = Some(5.0);
    }
    let _ = (a, b);
    assert!(!toasts.expire(4.5), "nothing expires yet");
    assert_eq!(toasts.messages().len(), 2);
    assert!(toasts.expire(5.0), "both expire at the deadline");
    assert!(toasts.is_empty());
}

#[test]
fn an_empty_stack_leaves_an_inert_layer_for_the_next_exit() {
    fn view(_: &State, _: &mut rune::Cx<State>) -> El {
        viewport(&State::default())
    }
    let mut rt = rune::Runtime::new(
        State::default(),
        view,
        (800.0, 600.0),
        rune::Env::new(true, 1.0),
    );
    rt.frame(0.0);
    let elements = rt.elements();
    assert!(
        elements
            .iter()
            .any(|e| e.key.as_deref() == Some("toast-layer")),
        "the layer stays mounted so a last toast's exit can play"
    );
    assert!(
        !elements.iter().any(|e| e
            .key
            .as_deref()
            .is_some_and(|k| k.starts_with("wolf-toast-"))),
        "no toasts when the list is empty"
    );
    assert!(
        elements
            .iter()
            .filter(|e| e.key.as_deref() == Some("toast-stack"))
            .all(|e| e.fill.a == 0.0 && e.border_color.is_none()),
        "the empty layer paints nothing"
    );
}

#[test]
fn newest_toast_sits_above_the_older_one_and_ends_64pt_up() {
    fn view(s: &State, _: &mut rune::Cx<State>) -> El {
        viewport(s)
    }
    let mut rt = rune::Runtime::new(
        State::default(),
        view,
        (1920.0, 1080.0),
        rune::Env::new(true, 1.0),
    );
    rt.update(|s, tx| {
        s.toasts.push(tx, ToastKind::Info, "Old", None);
        s.toasts.push(tx, ToastKind::Error, "New", None);
    });
    rt.frame(0.0);
    let elements = rt.elements();
    let index = |key: &str| {
        elements
            .iter()
            .position(|e| e.key.as_deref() == Some(key))
            .unwrap_or_else(|| panic!("{key}"))
    };
    // Dioxus `flex-col-reverse`: the first-pushed toast is closest to the bottom edge.
    assert!(index("wolf-toast-1") < index("wolf-toast-0"));
    let oldest = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("wolf-toast-0"))
        .unwrap();
    let newest = elements
        .iter()
        .find(|e| e.key.as_deref() == Some("wolf-toast-1"))
        .unwrap();
    assert_eq!(oldest.rect[2], 448.0, "w-[min(28rem,100vw-2rem)]");
    assert!(
        (oldest.rect[1] + oldest.rect[3] - (1080.0 - 64.0)).abs() < 0.5,
        "bottom-16"
    );
    assert!(
        newest.rect[1] + newest.rect[3] <= oldest.rect[1] + 0.5,
        "newest stacks above"
    );
}

#[test]
fn success_toast_uses_the_info_tone() {
    fn view(s: &State, _: &mut rune::Cx<State>) -> El {
        viewport(s)
    }
    let mut rt = rune::Runtime::new(
        State::default(),
        view,
        (800.0, 600.0),
        rune::Env::new(true, 1.0),
    );
    rt.update(|s, tx| {
        s.toasts.push(tx, ToastKind::Success, "Saved", None);
    });
    rt.frame(0.0);
    let toast = rt
        .elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some("wolf-toast-0"))
        .expect("toast");
    assert_eq!(
        toast.fill,
        crate::theme::palette().toast_card,
        "Dioxus has no success tone; success messages use bg-card/95"
    );
}

fn toasts_view(s: &State, _: &mut rune::Cx<State>) -> El {
    viewport(s)
}

/// A toast runtime whose empty first frame has already been drawn, so anything mounted
/// after it plays its entrance instead of landing as an initial mount. Built through `App`
/// so it enables Rune's rule that a commit no input caused lands its changes at once — the
/// rule the async toast tests exercise.
fn toasts_runtime() -> rune::Runtime<State> {
    let app = rune::App::new(rune::AppSpec::new(
        "toast-motion",
        (800.0, 600.0),
        State::default,
        toasts_view,
    ));
    let mut rt = app.headless_runtime((800.0, 600.0), rune::Env::new(true, 1.0));
    rt.frame(0.0);
    rt
}

fn toast_info(rt: &rune::Runtime<State>, key: &str) -> Option<rune::ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|element| element.key.as_deref() == Some(key))
}

fn step(rt: &mut rune::Runtime<State>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn toast_motion_stays_quick_and_never_overshoots() {
    assert!(
        motion::TOAST_IN.logical_duration() <= 0.25,
        "toast entrance is 250 ms or less"
    );
    assert!(
        motion::TOAST_OUT.logical_duration() <= 0.2,
        "toast exit is 200 ms or less"
    );
    // Timed curves cannot overshoot; the only spring left is the stack reflow, with no bounce.
    assert_eq!(motion::TOAST_REFLOW.bounce, 0.0, "no overshoot in reflow");
}

#[test]
fn an_async_toast_rises_and_fades_in() {
    let mut rt = toasts_runtime();
    // An API result or an image update, not a key or click: `rt.update` is an unprompted
    // commit, which is exactly how every real toast above arrives.
    rt.update(|s, tx| {
        s.toasts.push(tx, ToastKind::Info, "Saved", None);
    });
    rt.frame(1.0 / 60.0);

    let first = toast_info(&rt, "wolf-toast-0").expect("mounted");
    assert!(!first.exiting);
    assert!(
        first.opacity > 0.0 && first.opacity < 1.0,
        "the first frame is already fading in: {}",
        first.opacity
    );
    let start_y = first.rect[1];

    step(&mut rt, 60);
    let rested = toast_info(&rt, "wolf-toast-0").expect("still present");
    assert!(
        (rested.opacity - 1.0).abs() < 0.01,
        "arrived: {}",
        rested.opacity
    );
    assert!(
        rested.rect[1] < start_y,
        "it rises 12 pt into place: {} -> {}",
        start_y,
        rested.rect[1]
    );
    assert!(
        !rested.moving,
        "nothing keeps animating once it has arrived"
    );
}

#[test]
fn the_first_toast_off_the_inert_layer_plays_its_entrance() {
    let mut rt = toasts_runtime();
    assert!(
        toast_info(&rt, "toast-layer").is_some(),
        "the layer is already mounted, empty and inert, before the first toast"
    );
    assert!(toast_info(&rt, "wolf-toast-0").is_none());

    rt.update(|s, tx| {
        s.toasts.push(tx, ToastKind::Info, "First ever", None);
    });
    rt.frame(1.0 / 60.0);

    let first = toast_info(&rt, "wolf-toast-0").expect("the first toast mounted");
    assert!(
        first.opacity > 0.0 && first.opacity < 1.0,
        "the first toast ever rises from the inert layer: {}",
        first.opacity
    );
    step(&mut rt, 60);
    assert!(
        (toast_info(&rt, "wolf-toast-0").expect("arrived").opacity - 1.0).abs() < 0.01,
        "it settles at full opacity"
    );
}

#[test]
fn an_async_toast_still_rises_when_its_update_snaps_the_rest() {
    let mut rt = toasts_runtime();
    // A network result also closes a dialog or reloads the library with `tx.instant()`. The
    // toast is new in that instant commit; its own entrance must still play.
    rt.update(|s, tx| {
        s.toasts.push(tx, ToastKind::Error, "Failed", None);
        tx.instant();
    });
    rt.frame(1.0 / 60.0);

    let first = toast_info(&rt, "wolf-toast-0").expect("mounted");
    assert!(
        first.opacity > 0.0 && first.opacity < 1.0,
        "tx.instant() on the rest of the update does not cut the toast: {}",
        first.opacity
    );
    let start_y = first.rect[1];
    step(&mut rt, 60);
    let rested = toast_info(&rt, "wolf-toast-0").expect("still present");
    assert!((rested.opacity - 1.0).abs() < 0.01, "arrived");
    assert!(
        rested.rect[1] < start_y,
        "it still rises into place after an instant update"
    );
}

#[test]
fn an_expired_toast_fades_out_and_unmounts_after_its_exit() {
    let mut rt = toasts_runtime();
    rt.update(|s, tx| {
        s.toasts.push(tx, ToastKind::Info, "Saved", None);
    });
    step(&mut rt, 2);
    assert!(
        toast_info(&rt, "wolf-toast-0").is_some(),
        "mounted before the deadline"
    );
    let deadline = rt.state.toasts.items[0]
        .deadline
        .expect("the mount armed the 5 s deadline");

    // The app-wide poll path: a deadline wake, not an input.
    let mut expired = false;
    rt.update(|s, tx| expired = s.toasts.poll(deadline + 0.001, tx));
    assert!(expired);
    rt.frame(1.0 / 60.0);

    let leaving = toast_info(&rt, "wolf-toast-0").expect("drawn while it leaves");
    assert!(leaving.exiting, "the exit transition is playing");
    assert!(
        leaving.opacity < 1.0,
        "it fades out instead of cutting: {}",
        leaving.opacity
    );

    step(&mut rt, 12);
    assert!(
        toast_info(&rt, "wolf-toast-0").is_none(),
        "gone within the 200 ms exit budget"
    );
}

#[test]
fn the_stack_glides_into_the_slot_a_departing_toast_freed() {
    let mut rt = toasts_runtime();
    rt.update(|s, tx| {
        s.toasts.push_with(
            tx,
            ToastKind::Info,
            "Old",
            None,
            Some(Duration::from_secs(1)),
        );
        s.toasts.push_with(
            tx,
            ToastKind::Info,
            "New",
            None,
            Some(Duration::from_secs(60)),
        );
    });
    step(&mut rt, 20);
    let before = toast_info(&rt, "wolf-toast-1").expect("newer toast").rect;
    let deadline = rt.state.toasts.items[0]
        .deadline
        .expect("the mount armed the deadline");

    rt.update(|s, tx| {
        assert!(s.toasts.poll(deadline + 0.001, tx));
    });
    rt.frame(1.0 / 60.0);
    let first = toast_info(&rt, "wolf-toast-1")
        .expect("the survivor stays")
        .rect;
    step(&mut rt, 20);
    let rested = toast_info(&rt, "wolf-toast-1")
        .expect("the survivor stays")
        .rect;

    assert!(
        rested[1] > before[1],
        "the survivor moves down into the freed slot"
    );
    assert!(
        first[1] > before[1],
        "it starts moving on the first frame: {} -> {}",
        before[1],
        first[1]
    );
    assert!(
        first[1] < rested[1],
        "and glides there instead of jumping: {} -> {} -> {}",
        before[1],
        first[1],
        rested[1]
    );
}
