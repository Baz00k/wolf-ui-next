# Input behaviour

How every input device drives Wolf UI. The code lives in `src/input/`, `src/focus.rs` and
`src/shell/footer.rs`.

## One action model

Every device produces the same `input::Action`:

| Action | Keyboard | Gamepad |
| --- | --- | --- |
| Up / Down / Left / Right | Arrow keys | D-pad or left stick |
| Confirm | Enter or Space | South (A / Cross) |
| Back | Escape | East (B / Circle) |
| Menu | `F` | Start, or North (Y / Triangle / X) |
| PageUp / PageDown | PageUp / PageDown | Not mapped |

`input::dispatch` routes directions to `focus::move_focus`, Confirm to
`focus::activate_focused`, and Back/Menu/Page to the current screen. An action that did something
plays its sound; a no-op is silent.

## Keyboard

- Arrows move focus immediately on the first press. A held direction repeats after 500 ms, then
  every 175 ms, with no acceleration. When several directions are held, Left, then Right, then Up,
  then Down wins; releasing one reveals the next.
- Enter and Space press the focused control. Rune focuses a control on Space; Wolf UI sends that
  key for the focused control and recognises its own echo, so one press activates exactly once.
- Escape goes back one step: it closes the open dialog, otherwise leaves the current screen. It
  never repeats.
- `F` focuses the apps screen's first sort filter (Available). `F`, PageUp and PageDown keep the
  OS auto-repeat while held; Enter, Escape and directions do not.
- PageUp/PageDown page the focused element's nearest scroll viewport. The apps grid pages its own
  viewport.
- Tab and Shift-Tab are Rune's focus traversal. An open modal keeps them inside itself.
- Backspace stays with text editing. WASD, digits, Home, End, Insert and the other keys are not
  mapped globally; the PIN dialogs read digits themselves.

## Gamepad

- D-pad buttons and D-pad hat axes use a 0.45 deadzone; the D-pad wins over the stick. The left
  stick uses a radial 0.45 deadzone, picks the dominant axis, and breaks ties with `x`.
- A pressed direction fires once and then repeats on the same 500/175 ms schedule as the keyboard.
- South confirms, East goes back, Start and North open the screen's menu.
- Select/Guide, West, shoulders and triggers do nothing. Paging is keyboard-only, so a controller
  never advertises it.
- Nintendo controllers keep the same physical mapping: South is Confirm and East is Back. Family
  detection only changes the footer glyphs.
- Any gamepad action switches the input mode to that family. Connecting a pad restores focus when
  nothing is focused. Disconnecting keeps the last mode. A stick already held at connect does not
  fire a stale move.

## Pointer and touch

- Moving the mouse focuses the control under the pointer without scrolling. A click keeps the
  focus look. The control under a tap becomes the shared focus and the input mode becomes Touch.
- Touch never hovers, and a move with any button held is ignored, so a drag or a touch pan cannot
  steal focus.
- The mouse wheel and a touch drag scroll the native viewport without moving focus.
- The mouse back side button goes back exactly like Escape, including inside a dialog.
- Forward, middle and the other extra buttons are ignored.

## Footer hints

The bottom bar shows the actions available right now:

- Navigate is always shown.
- Back is shown when the screen can go back. An open dialog replaces it with Cancel.
- Sort is shown when focus is on an app card or the apps grid's Retry row.
- The focused control adds its own verb: Change, Turn on/off, Enter PIN, Check for updates,
  Actions, and so on.

Glyphs follow the last device used. A keyboard, mouse or touch screen shows the keyboard chips
(Arrows, Esc, F, Enter). PlayStation, Switch, Xbox and generic pads show their own labels.
The footer hints take no pointer input: a touch user goes back with the header Back button.

The bar is 56 pt tall at every window size. Below 640 pt it tightens its spacing and keeps only
Back/Cancel and the focused control's action, because Navigate and Sort are the hints a player can
do without being told.

## Focus

There is one focus system for all inputs. Every visible focusable element is a candidate; movement
picks the nearest neighbour in the pressed direction using its drawn rectangle. The header and the
body are separate areas: an arrow stays in its own area while that area has a control in the
pressed direction, so Left/Right walk the header row instead of dropping to a card below. Focus
does not wrap at an edge, and it is trapped inside an open modal.

Focus is product state: the focused key styles the control, drives the footer's Confirm hint and
is what the next arrow continues from. A screen restores the control the user left there, or its
entry control when the data has loaded. Entering a dialog and closing it returns focus to its
opener, or to the nearest live control when the opener is gone.

## Sounds

- Navigate: focus moved, the menu opened, or a page request was handled.
- Select: Confirm pressed something.
- Back: Back was handled.

Sounds are on by default and can be turned off on the settings page with the `sounds` grant.

## Idle cost

No input device polls. The gamepad reader blocks on the next event, the key-repeat worker blocks
until a direction is held, and the mouse only does work when it moves. The footer and focus system
never run per frame.

The idle proofs take a few seconds and are run explicitly:

```sh
cargo test gamepad_idle_cpu_proof -- --ignored --nocapture
cargo test keyboard_repeat_thread_is_idle_when_nothing_is_held -- --ignored --nocapture
```

## Known limits

- Rune's page action exposes no "did it move" result, so a page press at the top or bottom of a
  list still plays Navigate.
- A mouse press on the background blurs the visible focus. The next arrow resumes from the last
  focused control instead of jumping to the first candidate.
