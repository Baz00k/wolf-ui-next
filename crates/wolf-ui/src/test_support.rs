//! Helpers shared by the headless test modules.

use rune::{ElementInfo, Env, Key, KeyEvent, Mods, Runtime};

use crate::state::{Screen, State};

/// The canvas most sessions draw.
pub const TV: (f32, f32) = (1920.0, 1080.0);

/// Fixture data everywhere, icons from disk, no image pull in flight, on the profiles screen.
pub fn fixture_state() -> State {
    let mut s = State::default();
    crate::dev::fixtures::fill(&mut s);
    s.images.fixtures = true;
    s.domain.pulls = Default::default();
    s
}

/// The app exactly as `main` builds it (root view, poll hook, key capture hooks), settled.
pub fn app_runtime(size: (f32, f32), init: fn() -> State) -> Runtime<State> {
    let mut rt = crate::app(crate::spec(size, init)).headless_runtime(size, Env::new(true, 1.0));
    settle(&mut rt);
    rt
}

/// Long enough for focus, layout and every state spring and scroll glide to land.
pub fn settle(rt: &mut Runtime<State>) {
    for _ in 0..40 {
        rt.frame(1.0 / 60.0);
    }
}

/// A key press with no frame after it.
pub fn press(rt: &mut Runtime<State>, key: Key) {
    rt.key(KeyEvent {
        key,
        mods: Mods::default(),
    });
}

/// A key press, settled.
pub fn key(rt: &mut Runtime<State>, key: Key) {
    press(rt, key);
    settle(rt);
}

/// A gamepad action, settled: the gamepad thread calls `input::dispatch` directly.
pub fn pad(rt: &mut Runtime<State>, action: crate::input::Action) {
    rt.update(move |s, tx| {
        crate::input::dispatch(s, tx, action);
    });
    settle(rt);
}

/// Put focus on `key`, settled.
pub fn focus_on(rt: &mut Runtime<State>, key: impl Into<String>) {
    let key = key.into();
    rt.update(move |s, tx| crate::focus::focus_key(s, tx, key));
    settle(rt);
}

pub fn navigate(rt: &mut Runtime<State>, to: Screen) {
    rt.update(move |s, tx| crate::screens::navigate(s, tx, to));
    settle(rt);
}

/// The key of the element Rune shows focused, if any.
pub fn focused(rt: &Runtime<State>) -> Option<String> {
    rt.elements()
        .into_iter()
        .find(|e| e.focused)
        .and_then(|e| e.key)
}

/// Rune's focus and the product's focus agree, and name `key`.
#[track_caller]
pub fn assert_focus(rt: &Runtime<State>, key: &str, why: &str) {
    assert_eq!(focused(rt).as_deref(), Some(key), "Rune focus: {why}");
    assert_eq!(rt.state.focus.current(), Some(key), "product focus: {why}");
}

pub fn find(rt: &Runtime<State>, key: &str) -> Option<ElementInfo> {
    rt.elements()
        .into_iter()
        .find(|e| e.key.as_deref() == Some(key))
}

#[track_caller]
pub fn element(rt: &Runtime<State>, key: &str) -> ElementInfo {
    find(rt, key).unwrap_or_else(|| panic!("{key} is on screen"))
}

/// What the one [`crate::ui::percent`] on screen reads.
pub fn percent_shown(rt: &Runtime<State>) -> String {
    let path = element(rt, "percent").path;
    rt.elements()
        .into_iter()
        .filter(|e| e.path.starts_with(&path))
        .filter_map(|e| e.text)
        .collect()
}

/// Whether any element on screen draws exactly `text`.
pub fn shows_text(rt: &Runtime<State>, text: &str) -> bool {
    rt.elements()
        .iter()
        .any(|e| e.text.as_deref() == Some(text))
}
