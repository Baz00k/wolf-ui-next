//! The `focus-grid` scenes: two header buttons over a wrapped, scrolling grid of cards and an
//! optional modal dialog, a stand-in for the Dioxus `focus-grid` page. The focus engine's
//! behaviour tests (`focus/tests.rs`) drive this screen.

use rune::{Color, El, Key, KeyEvent, ScrollSpec, TextStyle, Tx, col, el, row, text};

use crate::focus::{NavDirection, move_focus, refresh_snapshot, resolve_entry, set_scroll_margin};
use crate::state::State;

/// What the `focus-grid` screen shows besides focus.
#[derive(Default)]
pub struct FocusGridState {
    /// Whether the sample modal dialog is open.
    pub dialog: bool,
    /// The last card/button pressed through `activate_focused`, shown in the header.
    pub pressed: Option<String>,
    /// How many presses reached a control, so the input→focus→Space path can prove "once".
    pub presses: u32,
}

const DEMO_CARDS: [&str; 14] = [
    "Hollow Knight",
    "Hades",
    "Celeste",
    "Tunic",
    "Dead Cells",
    "Stardew Valley",
    "Rogue Legacy 2",
    "Ori and the Blind Forest",
    "Cuphead",
    "Bastion",
    "Katana Zero",
    "Super Meat Boy",
    "Undertale",
    "Shovel Knight",
];

/// Card widths cycle so the wrapped grid is not a perfectly uniform sheet: four cards fit a
/// 1000 pt window (the size the tests use) and five fit the app's 1280 pt window.
const CARD_WIDTHS: [f32; 4] = [216.0, 228.0, 204.0, 240.0];
const CARD_HEIGHT: f32 = 220.0;

// Linear sRGB literals (Rune's `Color` channels are linear), converted from the sRGB hex in
// the comments so the demo reads like the rest of the launcher's dark surface.
const fn lin(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color { r, g, b, a }
}
/// `#0e0f14`
const BG: Color = lin(0.0044, 0.0048, 0.0070, 1.0);
/// `#1f2129`
const CARD: Color = lin(0.0137, 0.0152, 0.0222, 1.0);
/// `#e8ecf5`
const CARD_TEXT: Color = lin(0.8070, 0.8388, 0.9131, 1.0);
/// `#8c93a8`
const MUTED: Color = lin(0.2623, 0.2918, 0.3916, 1.0);
/// `#73a8ff`
const ACCENT: Color = lin(0.1714, 0.3916, 1.0, 1.0);
/// `#293042`
const CARD_FOCUSED: Color = lin(0.0222, 0.0296, 0.0545, 1.0);
/// `#171a21`
const DIALOG: Color = lin(0.0086, 0.0103, 0.0152, 1.0);
/// A 6%-white hairline for unfocused cards.
const HAIRLINE: Color = lin(1.0, 1.0, 1.0, 0.06);

/// First laid-out frame: focus the remembered key or the first focusable. `on_mount` is too
/// early (no layout yet, so nothing is focusable), and without focus no key reaches `on_key`.
fn boot(s: &mut State, _rect: [f32; 4], tx: &mut Tx) {
    // Dioxus `focus-grid` stand-in for `CardGridViewport`'s `scroll-py-6` at this window size.
    set_scroll_margin(s, "demo/scroll", 24.0);
    // A scene may seed the key it wants on screen; otherwise the first focusable.
    resolve_entry(s, tx, |_| None);
}

fn demo_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let dir = match ev.key {
        Key::Up => Some(NavDirection::Up),
        Key::Down => Some(NavDirection::Down),
        Key::Left => Some(NavDirection::Left),
        Key::Right => Some(NavDirection::Right),
        _ => None,
    };
    if let Some(dir) = dir {
        return move_focus(s, tx, dir);
    }
    if ev.key == Key::Tab {
        // Rune's own Tab traversal moves focus after this handler; pick the result up.
        refresh_snapshot(tx);
    }
    // Space / Return are left to Rune: it presses the focused control itself, which is the same
    // press the window capture hook's synthetic key routes. Handling them here would activate a
    // second time.
    false
}

fn ring(focused: bool) -> Color {
    if focused { ACCENT } else { HAIRLINE }
}

fn header_button(s: &State, key: &str, label: &str) -> El {
    let focused = s.focus.current() == Some(key);
    let key_owned = key.to_owned();
    let label_owned = label.to_owned();
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .size(160.0, 48.0)
        .radius(12.0)
        .fill(CARD)
        .border(2.0, ring(focused))
        .center()
        .on_press(move |s: &mut State| {
            s.dev.focus_grid.pressed = Some(key_owned.clone());
            s.dev.focus_grid.presses += 1;
        })
        .child(
            text(label_owned)
                .font(TextStyle::new(18.0, 600.0))
                .color(CARD_TEXT),
        )
}

fn card(s: &State, i: usize) -> El {
    let key = format!("grid/card-{i}");
    let focused = s.focus.current() == Some(key.as_str());
    let name = DEMO_CARDS[i % DEMO_CARDS.len()];
    let width = CARD_WIDTHS[i % CARD_WIDTHS.len()];
    let key_owned = key.clone();
    el().key(key)
        .role("button")
        .label(name)
        .focusable(true)
        .press_on_return()
        .size(width, CARD_HEIGHT)
        .radius(16.0)
        .fill(if focused { CARD_FOCUSED } else { CARD })
        .border(3.0, ring(focused))
        .padding(16.0)
        .on_press(move |s: &mut State| {
            s.dev.focus_grid.pressed = Some(key_owned.clone());
            s.dev.focus_grid.presses += 1;
        })
        .child(
            col()
                .justify_end()
                .w_full()
                .h_full()
                .gap(6.0)
                .child(
                    text(name)
                        .truncate()
                        .font(TextStyle::new(20.0, 700.0))
                        .color(CARD_TEXT),
                )
                .child(
                    text(format!("Card {}", i + 1))
                        .truncate()
                        .font(TextStyle::new(14.0, 400.0))
                        .color(MUTED),
                ),
        )
}

fn demo_dialog(s: &State) -> Option<El> {
    if !s.dev.focus_grid.dialog {
        return None;
    }
    let button = |key: &'static str, label: &str| {
        let focused = s.focus.current() == Some(key);
        let key_owned = key.to_owned();
        el().key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .press_on_return()
            .size(180.0, 48.0)
            .radius(12.0)
            .fill(CARD)
            .border(2.0, ring(focused))
            .center()
            .on_press(move |s: &mut State| {
                s.dev.focus_grid.pressed = Some(key_owned.clone());
                s.dev.focus_grid.presses += 1;
            })
            .child(
                text(label.to_owned())
                    .font(TextStyle::new(17.0, 600.0))
                    .color(CARD_TEXT),
            )
    };
    Some(
        col()
            .key("dialog")
            .role("dialog")
            .label("Quit the game?")
            .absolute(340.0, 150.0)
            .size(600.0, 320.0)
            .radius(20.0)
            .padding(28.0)
            .gap(20.0)
            .fill(DIALOG)
            .border(2.0, ACCENT)
            // An open modal makes its outside ancestors inert, and keys only bubble to allowed
            // ancestors, so the dialog carries the arrow handler itself. (The real app routes
            // gamepad input from `App::on_key_capture`, which is outside this scope.)
            .on_key(demo_key)
            .modal(true, |s: &mut State| s.dev.focus_grid.dialog = false)
            .child(
                text("Quit the game?")
                    .font(TextStyle::new(24.0, 700.0))
                    .color(CARD_TEXT),
            )
            .child(
                text("Your session will end and the launcher will close.")
                    .font(TextStyle::new(16.0, 400.0))
                    .color(MUTED),
            )
            .child(
                row()
                    .gap(12.0)
                    .child(button("dialog/quit", "Quit game"))
                    .child(button("dialog/keep", "Keep playing")),
            ),
    )
}

/// The `focus-grid` proof scene: two header buttons over a wrapped grid of 14 cards inside a
/// scroll viewport shorter than the grid, plus an optional modal dialog.
pub fn view(s: &State) -> El {
    s.focus.committing();
    let status = match &s.dev.focus_grid.pressed {
        Some(pressed) => format!("Activated: {pressed}"),
        None => "Enter / A activates the focused item".to_owned(),
    };

    let header = row()
        .key("demo/header")
        .w_full()
        .h(56.0)
        .gap(12.0)
        .items_center()
        .child(header_button(s, "header/profiles", "Profiles"))
        .child(header_button(s, "header/settings", "Settings"))
        .child(el().grow(1.0))
        .child(text(status).font(TextStyle::new(16.0, 500.0)).color(MUTED));

    let grid = row()
        .key("demo/grid")
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .children((0..DEMO_CARDS.len()).map(|i| card(s, i)));

    let scroll = col()
        .key("demo/scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(grid);

    let mut root = col()
        .key("demo/root")
        .w_full()
        .h_full()
        .padding(20.0)
        .gap(12.0)
        .fill(BG)
        .on_key(demo_key)
        .on_layout_tx(boot)
        .child(header)
        .child(scroll)
        .child(
            row().h(24.0).gap(16.0).child(
                text("D-pad / arrows move · A / Enter activates")
                    .font(TextStyle::new(14.0, 400.0))
                    .color(MUTED),
            ),
        );

    if let Some(dialog) = demo_dialog(s) {
        root = root.child(dialog);
    }
    root
}
