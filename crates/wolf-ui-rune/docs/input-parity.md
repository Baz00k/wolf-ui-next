# Input parity: `wolf-ui-rune` vs the Dioxus app

Audit of every input path in the Rune spike against the product spec
(`crates/wolf-ui/src/input/**`, `assets/focus-navigation.js`, `assets/ui-sounds.js`,
`assets/scroll-animation.js`, `docs/focus-navigation.md`), with the fix and its proof for each
difference.

Scope: `src/input/**` (owner), the input triggers in `src/audio.rs` (unchanged; gains and events
already matched), and the input-owned helpers added to `src/focus.rs`. One cross-file edit outside
that scope is listed at the end.

## Table

Dioxus behaviour is quoted from `keyboard_action_for_key` (`input/provider.rs`), the gamepad map
(`input/gamepad.rs`), `focus-navigation.js` and `ui-sounds.js`. "Rune before" is the spike at
`ccdbf04` before this work.

| Input | Dioxus behaviour | Rune before | Rune after |
| --- | --- | --- | --- |
| Arrow keys | Left/Right/Up/Down move focus; first press moves immediately, held repeats on the product schedule | Same map, same first move, same schedule | Unchanged (`every_dioxus_key_is_mapped_and_nothing_else_is`) |
| WASD | Not mapped (typed into the focused text field, otherwise nothing) | Not mapped | Unchanged; asserted unmapped |
| Enter | `UiAction::Accept`: press the focused control, play `select` | `Action::Confirm` → `focus::activate_focused`, play `select` | Unchanged |
| Space | `Accept` (a character `" "`), same as Enter | Same | Unchanged |
| Escape | `UiAction::Cancel`: close the open dialog, else go back a screen, play `back` only when a Rust handler consumed it | `Action::Back` → `screens::on_back`, play `back` when handled | Unchanged (same sound rule) |
| Backspace | Left to editing (`backspace_is_reserved_for_editing`); the PIN dialog pops a digit | Left to the focused editor; `dialogs/pin.rs` pops a digit | Unchanged |
| Tab / Shift-Tab | Browser traversal; inside a `data-focus-trap` it wraps from the last to the first control | Rune's own traversal, confined by `El::modal` | Unchanged; asserted not to reach `dispatch`, and a scripted run proves Tab/Shift-Tab stay inside a dialog |
| PageUp / PageDown | `scrollPage(focused, ±1)`: pages the focused element's nearest scroller by **80 %** of its height, smoothly, plays `navigate` only when it scrolled | Only the apps grid paged (`apps::page`); every other screen did nothing | Pages the focused element's nearest viewport on every screen (`focus::page`); apps grid keeps its own step; plays `navigate` when handled. Rune's page is 90 % and instant (see "Differences that remain") |
| Home / End | Not mapped; the browser scrolls the document, which does not scroll in this app → no effect | Nothing at the launcher level (Rune only uses them inside sliders/grouped lists) | Unchanged; asserted unmapped |
| F / f | `UiAction::Menu`: focus the first sort button (`#apps-filter button`, Available) on the apps screen, play `navigate` | `Action::Menu` → `apps::focus_filter`, play `navigate` when handled | Unchanged |
| Digits and other characters | Not mapped globally; the PIN dialog reads `0`–`9` itself | Not mapped globally; `dialogs/pin.rs` reads digits | Unchanged |
| OS auto-repeat | Directions are explicitly **not** forwarded to the repeat thread, `Accept` is swallowed, everything else (Cancel, Menu, PageUp/PageDown) is re-dispatched at the OS rate | Every mapped auto-repeat was swallowed | PageUp/PageDown/Menu keep their OS repeat (hold PageDown to keep scrolling, hold F to re-focus the filter); Accept, Escape and directions never repeat. Holding Escape must not pop several screens — the one deliberate divergence (see below) |
| Direction repeat | `input/repeat.rs`: first move immediately, then 500 ms, then every 175 ms, no acceleration; a new direction while another is held fires at once | Same constants, same order (left, right, up, down), precise deadline instead of a 16 ms poll | Unchanged; timings proven in `input::repeat::tests` |
| Repeat release | `onkeyup` removes the direction; repeat stops; releasing one of two held arrows reveals the other | Same | Unchanged (`a_held_direction_wins_over_the_others_in_product_order`) |
| Repeat at an edge | Keeps ticking, every move is a silent no-op | Same: `dispatch` returns false, no sound, `update_if` skips the redraw | Unchanged |
| Gamepad D-pad | `gilrs` `DPad*` buttons and the D-pad axes (0.45 deadzone); D-pad wins over the stick | Same | Unchanged |
| Left stick | Radial 0.45 deadzone, dominant axis, `x` wins ties, sign follows the axis | Same | Unchanged |
| Gamepad South (A / Cross) | `Accept` | `Action::Confirm` | Unchanged |
| Gamepad East (B / Circle) | `Cancel` | `Action::Back` | Unchanged |
| Gamepad North (Y / Triangle / X) | `Menu` (sort filter) | `Menu` | Unchanged |
| Gamepad Start | `Menu` | `Menu` | Unchanged |
| Gamepad Select / Guide | Not mapped | Not mapped | Unchanged; asserted no-op |
| Shoulders / triggers | **Not mapped**: `docs/focus-navigation.md` keeps page actions keyboard-only and the footer never advertises them to a controller | LB/RB/LT/RT were mapped to PageUp/PageDown | No longer mapped (`select_guide_and_shoulders_do_nothing`) |
| Analog trigger/button threshold | `value >= 0.5` on `ButtonChanged` (one action per crossing) | Same | Unchanged |
| Nintendo A/B swap | None: "Wolf UI does not swap these actions based on the detected controller family; family detection only changes the footer labels" | None | Unchanged; asserted |
| Controller family (glyphs) | Name matching: dualsense/dualshock/playstation/ps4/ps5 → PlayStation; nintendo/switch/joy-con → Switch; x-box/xbox/360 → Xbox; else Generic | Same table | Unchanged |
| Gamepad action sets the input mode | `update_source(Gamepad(family))` on every gamepad action — but a pad already connected at launch never sends `Connected`, so the footer stayed on keyboard glyphs | Mode was only set by `Connected` | Every action sets `InputMode::Gamepad(family)` (`a_pad_connected_before_the_first_button_is_still_the_active_device`) |
| Gamepad connect | `recover_focus()`: keep a valid focus, else focus the first candidate | Only changed the mode | `GamepadEvent::Connected` runs `focus::recover` (and does so when an action switches devices); `connecting_a_gamepad_restores_focus_when_nothing_is_focused` |
| Gamepad disconnect | Leaves the input source alone (footer keeps the last glyphs) | Same | Unchanged; asserted |
| Gamepad connect with a held stick | Reconciles absolute state each tick, so a held stick fires one move at connect | Resets the repeat on connect | Unchanged (a held stick does not fire a stale move) |
| Mouse hover | `pointermove`: focuses the focusable under the cursor, without scrolling, ignoring gaps, touch and the synthetic moves WebKit sends after scrolling | Not implemented: hover never moved focus | `input::pointer_moved` → `focus::hover_at` from `input::track_root` and every dialog panel (`ui::dialog::PointerHost`; a modal owns the pointer inside it): same rules, plus it ignores moves while a button is held and zero-distance moves. The target is picked from the presented frame (`Tx::element_at_with`), not the focus snapshot. See "Hover is focus" below |
| Mouse click | `onpointerdown` sets the source; the browser focuses and clicks the target | Rune focuses + presses a focusable on click; mode mirrored only per screen | Root observer mirrors the pressed element into the shared focus and sets `InputMode::Pointer`; `a_click_activates_the_target_and_keeps_the_shared_focus` |
| Mouse back side button (button 4) | `onmouseup` with `MouseButton::Fourth` → `navigator.go_back()` (no sound) | Not handled at all | `input::track_root`'s `on_button` on `PointerButton::Back` → `Action::Back`, i.e. exactly Escape including the `back` sound; `the_mouse_back_button_goes_back_like_escape` |
| Mouse back inside a dialog | Bubbles to `<main>`, so it navigates back a route even with a dialog open | Nothing | The dialog shell handles Back like Escape (dismiss), in `src/ui/dialog.rs`; `ui::dialog::tests::the_mouse_back_button_dismisses_like_escape` |
| Other extra buttons (forward, middle) | Ignored | Ignored | Ignored; asserted |
| Mouse wheel | Native overflow scrolling; never moves focus | Native Rune scroll viewport, with momentum | Unchanged; `the_mouse_wheel_scrolls_without_taking_focus` |
| Touch tap | `pointerdown` sets the source; the browser focuses and clicks the target | Tap activates; focus mirrored lazily (only on screens that wired the observer) | Root observer mirrors focus, `InputMode::Touch`; `a_touch_tap_activates_the_control_under_the_finger` |
| Touch drag | Native overflow scrolling (the webview's own pan) | Rune scroll viewport pans with the finger; never fires pointer-move, so no hover focus | Unchanged; `a_finger_drag_scrolls_the_viewport_instead_of_pressing`, `touch_never_hover_focuses` |
| Input mode | Only `MouseKeyboard` / `Gamepad(family)`; pointer and touch are one mode | `Keyboard`, `Pointer`, `Touch`, `Gamepad(family)` (touch hides the keyboard hints and keeps one tappable Back chip) | Unchanged (documented product decision in `shell/footer.rs`) |
| Sounds: move | `navigate` when focus moved, when it first focused something, or when the JS region fallback found a target | `Sound::Navigate` when `move_focus` returned true | Unchanged |
| Sounds: boundary bump | No sound when focus cannot move | No sound | Unchanged (asserted by the return values the sound calls gate on) |
| Sounds: confirm | `select` when the focused action dispatched or the element was activated | `Sound::Select` when `activate_focused` returned true (never for its own echo) | Unchanged |
| Sounds: back | `back` only when a Rust cancel handler consumed it | `Sound::Back` when `screens::on_back` handled it | Unchanged |
| Sounds: page | `navigate` only when the page actually scrolled | `navigate` whenever the apps grid page ran | `navigate` when the page was handled; at the very top/bottom of a list Rune still plays it (see below) |
| Sounds: menu | `navigate` when the menu handler ran | `navigate` when `focus_filter` handled it | Unchanged |
| Sound gains | navigate 0.15, select 0.18, back 0.13, overlapping voices, no throttle | Same values, mixed concurrently | Unchanged (`src/audio.rs`) |
| Idle cost | (Not applicable: the browser app is not measured here) | Gamepad thread blocks in `next_event_blocking(None)`; repeat thread blocks in `recv` when nothing is held | Unchanged; both proven at 0 ms of CPU: `input::gamepad::tests::gamepad_idle_cpu_proof` (10 s) and `input::keyboard::tests::keyboard_repeat_thread_is_idle_when_nothing_is_held` (5 s) |

## Hover is focus, and the cursor hides

Fixed after testing on hardware (`src/ui/interactive.rs`, `src/focus.rs::hover_at`,
`src/input/mod.rs::{pointer_moved, pointer_cursor}`):

- **One highlight.** Every control is built on `ui::interactive` (Button, `focusable_tx`, cards,
  dialog rows, the header icon buttons, the app card). It defines rest, focused and disabled once
  and paints no Rune hover style: hovering focuses, so the hovered look *is* the focus look.
  Press feedback stays. Disabled controls carry no focus styles at all: Rune hands focus from a
  control that turns disabled to the modal panel, and a focus-visible ancestor lights the focus
  styles of its non-focusable descendants (a pending End session showed both buttons focused).
- **Hover compares with what Rune shows.** A background press blurs Rune's focus while the
  product still remembers the control; hovering it again now focuses it (it used to be a no-op).
- **Hover picks from the presented frame.** A library replacing its loading skeleton in the same
  rect never re-reported layout, so the snapshot had no cards; `hover_at` no longer depends on it.
- **A mouse click keeps the look.** Rune's pointer press hides the ring; `focus::press_at` shows
  it again for mouse (not touch) presses.
- **Cursor.** Any keyboard or gamepad action hides the cursor everywhere (`Cursor::Hidden` on the
  root, control cursors unset); the next real mouse move shows it. A move to the same point (a
  compositor re-sending pointer enter after the cursor image changed, or layout moving under a
  still pointer) neither shows it nor takes focus.

Tests: `input::tests::{a_hovered_button_looks_exactly_like_a_focused_one,
the_keyboard_hides_the_cursor_until_the_mouse_really_moves, a_mouse_click_keeps_the_hovered_focus_look}`,
`integration_tests::{hovering_a_card_works_right_after_the_library_replaces_its_skeleton,
hovering_back_again_after_a_background_click_focuses_it, hovering_a_dialog_row_focuses_it,
a_pending_end_session_paints_no_focus_on_its_disabled_buttons,
a_busy_app_action_menu_paints_no_focus_on_its_disabled_rows,
the_hovered_header_button_looks_exactly_like_the_focused_one}`.

## Differences that remain

These are known and deliberate, or blocked by a Rune API limit.

1. **Escape auto-repeat.** Dioxus re-dispatched `Cancel` at the OS repeat rate, so holding Escape
   walked back through every screen. Rune swallows it: Accept, Escape and directions fire once per
   press; PageUp/PageDown and Menu keep their OS repeat because repeating them is idempotent and
   useful. This is the only place the two maps differ on purpose.
2. **Page size and feel.** `scroll-animation.js` pages by 80 % of the viewport with
   `behavior: "smooth"`; `Tx::scroll_page` pages by 90 % and is instant, and it exposes no
   "did it move" result. So Rune pages slightly further, without the glide, and plays `navigate`
   even on a page request that clamps at the top or bottom of a list. Matching would need a Rune
   API change (an offset reader or an 80 %/animated page).
3. **Hover during a held button.** The JS engine focuses whatever the pointer passes over even
   mid-drag; Rune skips moves while any button is held (`PointerEvent::pressing`), so a press-drag
   (for example a scrollbar or a touch pan) can never steal focus. Plain hovers are identical.
4. **Press on plain background.** Both blur the focused control. The next arrow in Dioxus focuses
   the first candidate (`focusFirst`); in Rune `move_focus` resumes from the element that had focus
   before the click, which is the more forgiving behaviour and keeps "focus state is product
   state" true. Deliberate.
5. **Touch is its own mode.** Dioxus folds touch into `MouseKeyboard`, so the footer keeps
   keyboard hints on a phone. Rune's `InputMode::Touch` shows one tappable Back chip instead. This
   is a footer product decision (documented in `src/shell/footer.rs`) rather than an input
   difference: taps, pans and activation behave identically.
6. **Menu hint in the footer.** Dioxus draws an `F`/`Y`/`Triangle`/`X` "Sort" hint when the
   focused element declares the Menu action. Rune's footer builds a static hint list, so the
   Menu action works (F, Start, North) but is not advertised. That is `src/shell/footer.rs`
   (shell owner), not an input-map difference.
7. **Gamepad connect with a held stick.** Dioxus reconciles the pad's absolute state every tick, so
   a stick already deflected at connect fires one move; Rune resets the repeat on connect and waits
   for a real change. Both then behave identically.
8. **Controller glyph swap.** None, by spec: `docs/focus-navigation.md` says family detection only
   changes labels. Matching.

## Proof

Unit and headless-runtime tests (`cargo test` in `crates/wolf-ui-rune`):

- `input::tests::every_dioxus_key_is_mapped_and_nothing_else_is` — the whole keymap, including
  every key the browser app left alone (Tab, Backspace, Delete, Home, End, Insert, WASD, digits).
- `input::tests::os_auto_repeat_pages_and_sorts_but_never_accepts_or_goes_back`
- `input::tests::a_repeated_key_does_not_reach_dispatch_twice`
- `input::tests::shift_tab_and_tab_stay_rune_focus_traversal`
- `input::tests::hovering_focuses_the_element_under_the_pointer`
- `input::tests::touch_never_hover_focuses`
- `input::tests::the_mouse_back_button_goes_back_like_escape`
- `input::tests::a_click_activates_the_target_and_keeps_the_shared_focus`
- `input::tests::a_touch_tap_activates_the_control_under_the_finger`
- `input::tests::a_finger_drag_scrolls_the_viewport_instead_of_pressing`
- `input::tests::the_mouse_wheel_scrolls_without_taking_focus`
- `input::tests::page_keys_scroll_the_focused_elements_viewport`
- `input::tests::pointer_and_touch_presses_update_the_mode`
- `input::gamepad::tests::{a_gamepad_action_switches_the_input_mode_and_dispatches,
  a_pad_connected_before_the_first_button_is_still_the_active_device,
  connecting_a_gamepad_restores_focus_when_nothing_is_focused,
  disconnecting_a_gamepad_keeps_the_last_input_mode, select_guide_and_shoulders_do_nothing,
  nintendo_layout_keeps_south_accept_and_east_back, gamepad_action_buttons_use_gilrs_layout,
  analog_button_changes_only_fire_on_press_threshold, dpad_axes_respect_the_deadzone_and_direction_priority,
  stick_directions_use_a_radial_deadzone_and_follow_the_sign,
  pushed_stick_fires_once_until_released_and_reverses_cleanly, dioxus_held_direction_order_is_preserved,
  common_gamepad_families_are_classified, wolf_virtual_gamepads_are_classified}`
- `input::keyboard::tests::{arrows_map_to_directions, confirm_and_back_map_like_the_dioxus_app,
  page_keys_are_mapped, backspace_is_reserved_for_editing,
  a_held_direction_wins_over_the_others_in_product_order}`
- `input::repeat::tests::{direction_change_fires_once_and_waits_before_repeating,
  repeats_every_repeat_delay_after_the_initial_one, clearing_direction_stops_repeats_until_new_direction,
  wait_duration_points_at_the_next_repeat}`
- `ui::dialog::tests::the_mouse_back_button_dismisses_like_escape`

Idle-cost proofs (run explicitly, they sleep):

```sh
cargo test gamepad_idle_cpu_proof -- --ignored --nocapture
# gamepad idle: elapsed=10s, events=0, cpu=0 ms
cargo test keyboard_repeat_thread_is_idle_when_nothing_is_held -- --ignored --nocapture
# keyboard repeat idle: elapsed=5.0001s, cpu=0 ms
```

Real-app scripts (`scripts/run.sh`, 1280x720, trees read with `--tree-at`):

| Proof | Script | Result |
| --- | --- | --- |
| Hover moves the one focus state | `hover.json`: move to `apps/card/2038674284`, then to (640, 300) | `focused` = `apps/card/2038674284` at 0.2 s, `apps/card/2038674283` at 0.5 s |
| Mouse back goes back | `mouse-back.json`: hover a card, press button 4 | 0.2 s: apps grid focused on `apps/card/2038674283`; 0.8 s: `profiles/card/alice` |
| Mouse back closes a dialog like Escape | `dialog-back.json` over `--scene dialog-app` | 0.1 s: `dialog-panel` open on `dialog/app/start`; 0.5 s: no dialog |
| OS repeat pages, never goes back | `repeat.json`: auto-repeat PageDown, then Escape, then Enter | grid scrolls (first card y 168 → −352) and the screen never changes |
| Tab stays inside a dialog | `tab-trap.json` over `--scene dialog-app` | Tab, Tab, Shift-Tab, Shift-Tab walks `dialog/app/start → coop → update → cancel → dialog-close` and never leaves the modal |

(The scripts live in `/tmp/wolf-rune-proof/input/`; they are one-line JSON arrays that can be
re-created from the table.)

## Cross-file edit outside the input area

`src/ui/dialog.rs` (dialog owner): `dialog_with_footer` now handles the mouse back side button on
its scrim and its modal panel, calling the dialog's own dismiss — an open modal owns every press
inside it, so the window-wide handler in `input::track_root` cannot hear the button there. Back
behaves exactly like Escape.
