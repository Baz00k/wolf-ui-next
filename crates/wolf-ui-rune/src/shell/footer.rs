//! The bottom action-hint bar: what Navigate / Back / Sort / Confirm do right now, with glyphs
//! that match the device the user last touched.
//!
//! Port of `crates/wolf-ui/src/components/action_footer.rs` and the keyboard/gamepad label maps in
//! `crates/wolf-ui/src/input/`. The browser resolves hints from DOM attributes:
//!
//! * the root scope always promises `Navigate`, plus `Cancel "Back"` once history exists;
//! * the apps grid scope adds `Menu "Sort"`;
//! * an open dialog's scope promises `Cancel "Cancel"`;
//! * the focused control promises `Accept` with its own action label.
//!
//! Here the same list is derived from `State`: the focused control's authored label (captured by
//! [`crate::focus`] with every element snapshot) replaces the `data-actions` attribute, and the
//! scopes above are the screen/state checks in [`hints`]. Nothing polls.
//!
//! Geometry is **not** scaled per breakpoint: the Dioxus footer is a fixed 56 pt bar
//! with 32 pt keycaps and 14 pt mono labels at every window size, and 1:1 fidelity is the point.
//! Those are design points: the global UI scale ([`crate::theme::ui_scale`]) draws them at 2×
//! the pixels on a 4K stream, so the bar keeps its share of the screen.
//! The hints are informational; in Dioxus the bar is `pointer-events-none`, so touch and pointer
//! users go back through the header button, and every input mode keeps the same chip labels
//! (a mouse and a touch screen both count as `MouseKeyboard` there).

use rune::{Cx, El, Shadow, TextStyle, el, row, text};

use crate::input::{GamepadFamily, InputMode, input_mode};
use crate::state::State;
use crate::theme::{palette, radius, space, type_};

/// Dioxus `h-14`.
const HEIGHT: f32 = 56.0;
/// Dioxus `min-h-8`.
const KEY_HEIGHT: f32 = 32.0;
/// Dioxus `px-2.5` (10 pt each side). The extra 1 pt is the border: the browser draws it
/// outside the padding box, while Rune's border paints inside the element's box.
const KEY_PAD: f32 = 11.0;
/// Dioxus `text-sm font-bold` in a monospace family.
const KEY_FONT: TextStyle = TextStyle::new(14.0, 700.0).lh(14.0).mono();

/// What a footer entry does, so the glyph follows the input source.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Navigate,
    Confirm,
    Cancel,
    Menu,
}

/// One footer entry after the mode has decided what to show.
struct Hint {
    /// Stable key for focus-tree proofs and tests.
    key: &'static str,
    kind: Kind,
    label: String,
}

pub fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let c = palette();
    let mode = input_mode(s);

    let mut bar = row()
        .key("shell/footer")
        .w_full()
        .h(HEIGHT)
        .items_center()
        .justify_end()
        .px(space::S8)
        .gap(space::S6)
        // The hints are right-aligned, so a label change or a hint appearing/disappearing
        // re-lays out every hint to its left. Rune animates layout by default, which slid the
        // whole bar in peripheral vision on every focus move. Land this bar's layout at once:
        // hints take their final places on the frame they change. Delete this line to bring the
        // slide back.
        .instant_changes()
        // Dioxus `border-t border-border/30`: 1 px of 15 % white at 30 %.
        .border_sides([1.0, 0.0, 0.0, 0.0], c.border.alpha(0.15 * 0.3))
        // Dioxus `bg-card/90`.
        .fill(c.card.alpha(0.9))
        // Dioxus `z-500`: the footer paints over the dialog scrim (`z-100`) and under toasts
        // (`z-1000`), so its hints stay readable while a dialog is open.
        .paint_order(500);

    for hint in hints(s) {
        bar = bar.child(hint_el(hint, mode));
    }
    bar
}

/// The hint list, in the order the Dioxus footer collects it: root scope, focused scope, then the
/// focused control. A hint keyed by action replaces an earlier one in place (`Cancel` takes the
/// `Back` slot while a dialog is open), which is why the order below is root → dialog → accept.
fn hints(s: &State) -> Vec<Hint> {
    let modal = s.dialogs.open.is_some() || s.shell.session_dialog;
    let mut hints = Vec::with_capacity(4);

    hints.push(Hint {
        key: "shell/footer/navigate",
        kind: Kind::Navigate,
        label: "Navigate".to_owned(),
    });
    if modal {
        // Every Dioxus dialog scope promises `Cancel "Cancel"`.
        hints.push(Hint {
            key: "shell/footer/back",
            kind: Kind::Cancel,
            label: "Cancel".to_owned(),
        });
    } else if crate::shell::can_go_back(s) {
        hints.push(Hint {
            key: "shell/footer/back",
            kind: Kind::Cancel,
            label: "Back".to_owned(),
        });
    }
    if !modal && apps_grid_focused(s) {
        // `apps.rs` puts `data-scope-actions` on the grid section only: the filter buttons and
        // header controls live in the top-bar scope and show no Sort hint.
        hints.push(Hint {
            key: "shell/footer/sort",
            kind: Kind::Menu,
            label: "Sort".to_owned(),
        });
    }
    if let Some(label) = accept_label(s) {
        hints.push(Hint {
            key: "shell/footer/select",
            kind: Kind::Confirm,
            label,
        });
    }
    hints
}

/// Whether focus is inside the apps library region, the only screen scope with extra hints.
fn apps_grid_focused(s: &State) -> bool {
    let Some(key) = s.focus.current() else {
        return false;
    };
    key.starts_with("apps/card/") || key == "apps/retry"
}

/// The focused control's Confirm hint label, exactly as the Dioxus `data-actions` attribute would
/// carry it. `None` when nothing focused has one (the footer then stops at Navigate/Back).
fn accept_label(s: &State) -> Option<String> {
    let key = s.focus.current()?;
    let label = s.focus.label_of(key)?;
    // Dioxus controls default their `action_label` to "Select" and only some declare their own.
    // Rune controls always author an accessible label, so the ones that describe their content
    // there (cards, retry buttons) are mapped back to the shared vocabulary.
    Some(
        if label.starts_with("Actions for ") {
            "Actions"
        } else if label.starts_with("Play as ")
            || label.starts_with("Unlock ")
            || label.starts_with("Join ")
            || label == "Retry"
        {
            "Select"
        } else if key.starts_with("dialog/device/") && key != "dialog/device/cancel" {
            // Settings pickers: every choice row picks that value.
            "Select"
        } else if label.starts_with("Change ") {
            // Settings choice rows ("Change controller type") open their picker.
            "Change"
        } else if let Some(rest) = label.strip_prefix("Turn ") {
            // Settings toggles ("Turn off interface sounds"): the verb is the hint.
            if rest.starts_with("off ") {
                "Turn off"
            } else {
                "Turn on"
            }
        } else if label.starts_with("Enter PIN for ") {
            // Settings pair requests open the PIN pad for that device.
            "Enter PIN"
        } else if label == "Updating Wolf UI" || label == "Downloading Wolf UI" {
            // A running update has nothing to confirm.
            return None;
        } else if label == "Update Wolf UI image" {
            // Dioxus's single update action is `action_label: "Update image"`; the Rune button's
            // accessible name is longer because it lists other images too.
            "Update image"
        } else {
            return Some(label.to_owned());
        }
        .to_owned(),
    )
}

fn hint_el(hint: Hint, mode: InputMode) -> El {
    let c = palette();

    row()
        .key(hint.key)
        .items_center()
        .gap(space::S2)
        .child(keycap(glyph(mode, hint.kind)))
        .child(
            text(hint.label)
                .key("label")
                // Dioxus `text-base font-medium leading-none text-muted-foreground`.
                .font(type_::BUTTON)
                .color(c.muted_foreground),
        )
}

/// Dioxus `kbd`: 32 pt tall, 10 pt side padding, 1 px border at 80 % of the border token, card
/// fill, a 14 pt bold uppercase monospace label and a 1 px inset highlight at the bottom.
fn keycap(label: &'static str) -> El {
    let c = palette();

    el().key("keycap")
        .h(KEY_HEIGHT)
        .min_w(KEY_HEIGHT)
        .center()
        .px(KEY_PAD)
        .radius(radius::MD)
        .border(1.0, c.border.alpha(0.15 * 0.8))
        .fill(c.card)
        .box_shadow(Shadow {
            x: 0.0,
            y: -1.0,
            blur: 0.0,
            spread: 0.0,
            color: rune::Color::WHITE.alpha(0.12),
            inset: true,
        })
        .child(
            text(label)
                .key("text")
                .font(KEY_FONT)
                .color(c.card_foreground)
                .text_case(rune::TextCase::Uppercase),
        )
}

/// Dioxus glyph labels per source. Pointer and touch use the keyboard labels: the browser treats
/// both as `MouseKeyboard`, and a touch screen has no buttons to name.
fn glyph(mode: InputMode, kind: Kind) -> &'static str {
    match mode {
        InputMode::Keyboard | InputMode::Pointer | InputMode::Touch => keyboard_label(kind),
        InputMode::Gamepad(GamepadFamily::PlayStation) => playstation_label(kind),
        InputMode::Gamepad(GamepadFamily::Switch) => switch_label(kind),
        InputMode::Gamepad(GamepadFamily::Xbox | GamepadFamily::Generic) => xbox_label(kind),
    }
}

fn keyboard_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "Enter",
        Kind::Cancel => "Esc",
        Kind::Menu => "F",
        Kind::Navigate => "Arrows",
    }
}

fn xbox_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "A",
        Kind::Cancel => "B",
        Kind::Menu => "Y",
        Kind::Navigate => "D-pad",
    }
}

fn playstation_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "Cross",
        Kind::Cancel => "Circle",
        Kind::Menu => "Triangle",
        Kind::Navigate => "D-pad",
    }
}

fn switch_label(kind: Kind) -> &'static str {
    match kind {
        Kind::Confirm => "A",
        Kind::Cancel => "B",
        Kind::Menu => "X",
        Kind::Navigate => "D-pad",
    }
}

#[cfg(test)]
mod tests {
    use rune::{App, AppSpec, Env, Runtime};

    use super::*;
    use crate::state::{Screen, State};

    const SIZE: (f32, f32) = (1280.0, 720.0);

    fn state(screen: Screen) -> State {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        s.images.fixtures = true;
        s.domain.pulls = Default::default();
        s.screen = screen;
        s
    }

    fn runtime(screen: Screen) -> Runtime<State> {
        let app = App::new(AppSpec::new(
            "footer-test",
            SIZE,
            State::default,
            crate::screens::view,
        ));
        let mut rt = app.headless_runtime(SIZE, Env::new(true, 1.0));
        rt.update(move |s, tx| {
            *s = state(screen.clone());
            tx.instant();
        });
        settle(&mut rt);
        rt
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn apps() -> Screen {
        Screen::ProfileApps {
            profile_id: crate::fixtures::STRESS_PROFILE_ID.to_owned(),
        }
    }

    fn hints_now(rt: &Runtime<State>) -> Vec<(&'static str, String)> {
        hints(&rt.state)
            .into_iter()
            .map(|hint| (hint.key, hint.label))
            .collect()
    }

    fn labels(rt: &Runtime<State>) -> Vec<String> {
        hints(&rt.state)
            .into_iter()
            .map(|hint| hint.label)
            .collect()
    }

    fn first_card(rt: &Runtime<State>) -> String {
        let profile = crate::fixtures::STRESS_PROFILE_ID;
        let data = rt.state.domain.apps_ready(profile).expect("fixture apps");
        let card = crate::domain::apps::app_cards(data, profile, rt.state.apps.filter)
            .first()
            .cloned()
            .expect("the stress profile has apps");
        format!("apps/card/{}", card.id)
    }

    /// Every hint's layout rect, in hint order, as the presented elements report them.
    fn hint_rects(rt: &Runtime<State>) -> Vec<(&'static str, [f32; 4])> {
        let elements = rt.elements();
        hints(&rt.state)
            .into_iter()
            .filter_map(|hint| {
                let element = elements
                    .iter()
                    .find(|element| element.key.as_deref() == Some(hint.key))?;
                Some((hint.key, element.rect))
            })
            .collect()
    }

    #[test]
    fn focus_changes_land_every_hint_in_place_on_the_first_frame() {
        // The final layout: a filter focused, so Sort is gone and the Confirm hint reads A-Z.
        let mut target = runtime(apps());
        target.update(|s, tx| crate::focus::focus_key(s, tx, "apps/filter/alphabetical"));
        settle(&mut target);
        let final_rects = hint_rects(&target);

        // From an app card focused (Navigate / Back / Sort / Actions), move to the filter.
        let mut rt = runtime(apps());
        let card = first_card(&rt);
        rt.update(|s, tx| crate::focus::focus_key(s, tx, card));
        settle(&mut rt);
        let before = hint_rects(&rt);
        assert_ne!(
            before, final_rects,
            "the focus move really does change the bar's hints"
        );

        rt.update(|s, tx| crate::focus::focus_key(s, tx, "apps/filter/alphabetical"));
        rt.frame(1.0 / 60.0);
        assert_eq!(
            hint_rects(&rt),
            final_rects,
            "hints (and their neighbours) must not slide on later frames"
        );
    }

    #[test]
    fn app_card_focused_shows_the_four_dioxus_hints() {
        let mut rt = runtime(apps());
        let card = first_card(&rt);
        rt.update(|s, tx| crate::focus::focus_key(s, tx, card));
        settle(&mut rt);

        assert_eq!(
            hints_now(&rt),
            vec![
                ("shell/footer/navigate", "Navigate".to_owned()),
                ("shell/footer/back", "Back".to_owned()),
                ("shell/footer/sort", "Sort".to_owned()),
                ("shell/footer/select", "Actions".to_owned()),
            ],
            "apps with an app card focused: Arrows Navigate / Esc Back / F Sort / Enter Actions"
        );
    }

    #[test]
    fn profiles_root_card_shows_navigate_and_select() {
        let rt = runtime(Screen::Profiles);
        assert_eq!(
            labels(&rt),
            vec!["Navigate", "Select"],
            "profiles is the root (no Back) and PersonaCard's action label is the default Select"
        );
    }

    #[test]
    fn filter_focus_drops_the_sort_hint_and_uses_the_filter_label() {
        let mut rt = runtime(apps());
        rt.update(|s, tx| crate::focus::focus_key(s, tx, "apps/filter/alphabetical"));
        settle(&mut rt);

        assert_eq!(labels(&rt), vec!["Navigate", "Back", "A-Z"]);
    }

    #[test]
    fn header_back_focus_matches_the_dioxus_element_actions() {
        let mut rt = runtime(apps());
        rt.update(|s, tx| crate::focus::focus_key(s, tx, "shell/back"));
        settle(&mut rt);

        assert_eq!(
            labels(&rt),
            vec!["Navigate", "Back", "Back"],
            "the focused Back button promises Accept \"Back\" on top of the global Esc Back"
        );
    }

    #[test]
    fn dialog_swaps_the_back_hint_for_cancel_and_names_the_focused_action() {
        let mut rt = runtime(apps());
        let card = first_card(&rt);
        let app_id = card.trim_start_matches("apps/card/").to_owned();
        rt.update(move |s, tx| {
            crate::dialogs::open(
                s,
                tx,
                crate::dialogs::Dialog::AppActions {
                    profile_id: crate::fixtures::STRESS_PROFILE_ID.to_owned(),
                    app_id,
                },
            )
        });
        settle(&mut rt);

        let labels = labels(&rt);
        assert_eq!(
            labels.first().map(String::as_str),
            Some("Navigate"),
            "the root scope still promises Navigate"
        );
        assert_eq!(
            labels.get(1).map(String::as_str),
            Some("Cancel"),
            "the dialog scope replaces the Back slot with Cancel"
        );
        assert_eq!(
            labels.get(2).map(String::as_str),
            Some("Start"),
            "the focused dialog action names the Confirm hint"
        );
        assert!(
            hints(&rt.state)
                .iter()
                .all(|hint| hint.key != "shell/footer/sort"),
            "the grid's Sort hint is out of scope while the dialog is open"
        );
    }

    #[test]
    fn pointer_and_touch_keep_the_keyboard_chips_like_dioxus() {
        for mode in [InputMode::Keyboard, InputMode::Pointer, InputMode::Touch] {
            assert_eq!(glyph(mode, Kind::Navigate), "Arrows");
            assert_eq!(glyph(mode, Kind::Confirm), "Enter");
            assert_eq!(glyph(mode, Kind::Cancel), "Esc");
            assert_eq!(glyph(mode, Kind::Menu), "F");
        }
    }

    #[test]
    fn gamepad_families_use_their_own_button_names() {
        let xbox = InputMode::Gamepad(GamepadFamily::Xbox);
        assert_eq!(
            [
                glyph(xbox, Kind::Confirm),
                glyph(xbox, Kind::Cancel),
                glyph(xbox, Kind::Menu)
            ],
            ["A", "B", "Y"]
        );
        let generic = InputMode::Gamepad(GamepadFamily::Generic);
        assert_eq!(
            glyph(generic, Kind::Confirm),
            "A",
            "generic pads use Xbox names"
        );

        let playstation = InputMode::Gamepad(GamepadFamily::PlayStation);
        assert_eq!(
            [
                glyph(playstation, Kind::Confirm),
                glyph(playstation, Kind::Cancel),
                glyph(playstation, Kind::Menu),
            ],
            ["Cross", "Circle", "Triangle"]
        );

        let switch = InputMode::Gamepad(GamepadFamily::Switch);
        assert_eq!(
            [
                glyph(switch, Kind::Confirm),
                glyph(switch, Kind::Cancel),
                glyph(switch, Kind::Menu)
            ],
            ["A", "B", "X"]
        );
    }

    #[test]
    fn bar_and_keycaps_keep_the_dioxus_pixel_geometry() {
        let rt = runtime(apps());
        let elements = rt.elements();

        let bar = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("shell/footer"))
            .expect("footer bar");
        assert_eq!(
            bar.rect[3], HEIGHT,
            "Dioxus h-14: 56 pt, not scaled by the theme"
        );

        let caps: Vec<_> = elements
            .iter()
            .filter(|e| e.key.as_deref() == Some("keycap"))
            .collect();
        assert!(!caps.is_empty(), "the footer draws keycaps");
        for cap in caps {
            assert_eq!(cap.rect[3], KEY_HEIGHT, "Dioxus min-h-8: 32 pt tall");
            assert!(
                cap.rect[2] >= KEY_HEIGHT,
                "Dioxus min-w-8: never narrower than a square"
            );
        }
    }
}
