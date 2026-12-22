use super::*;
use crate::test_support::{TV, app_runtime, element, find, fixture_state};

const FIRST: &str = "wolf-toast-0";

fn step(rt: &mut rune::Runtime<State>, frames: usize) {
    for _ in 0..frames {
        rt.frame(1.0 / 60.0);
    }
}

#[test]
fn toasts_stack_upwards_above_the_footer() {
    let mut rt = app_runtime(TV, fixture_state);
    rt.update(|s, tx| {
        s.toasts.push(tx, ToastKind::Info, "Old", None);
        s.toasts.push(tx, ToastKind::Error, "New", None);
    });
    step(&mut rt, 60);
    let bottom = |key: &str| {
        let rect = element(&rt, key).rect;
        rect[1] + rect[3]
    };
    let old_top = element(&rt, FIRST).rect[1];
    assert!(bottom("wolf-toast-1") <= old_top, "newest on top");
    let hints = element(&rt, "shell/footer/navigate").rect[1];
    assert!(bottom(FIRST) <= hints, "the footer's hints stay readable");
}

/// A network result pushes its toast in the same update that closes a dialog or reloads the
/// library with `tx.instant()`: the rest snaps, the toast still fades in. When it expires it fades
/// out and unmounts, and nothing is left running.
#[test]
fn a_toast_fades_in_and_out_and_then_costs_nothing() {
    let mut rt = app_runtime(TV, fixture_state);
    rt.update(|s, tx| {
        s.toasts.push(tx, ToastKind::Error, "Failed", None);
        tx.instant();
    });
    step(&mut rt, 1);
    let opacity = element(&rt, FIRST).opacity;
    assert!(opacity > 0.0 && opacity < 1.0, "fading in: {opacity}");
    step(&mut rt, 60);
    assert!((element(&rt, FIRST).opacity - 1.0).abs() < 0.01);
    let wake = rt.wake_deadline();
    assert!(wake.is_some(), "its expiry is armed");

    // Nothing else happens on the screen: the armed wake alone takes it down.
    step(&mut rt, 60 * 5);
    assert!(find(&rt, FIRST).is_none_or(|toast| toast.exiting));
    step(&mut rt, 60);
    assert!(find(&rt, FIRST).is_none());
    assert!(rt.wake_deadline().is_none() && !rt.animating);
}
