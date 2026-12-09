# Focus movement, motion and scrolling

What the Dioxus launcher does (`crates/wolf-ui/assets/focus-navigation.js`,
`crates/wolf-ui/assets/scroll-animation.js`, `docs/focus-navigation.md`, the Tailwind classes in
`crates/wolf-ui/src/components`) and what this Rune app does instead. Owner: `src/focus.rs`,
`src/focus/tests.rs`, `theme::motion`.

## Directional focus

Ported rule for rule from `directionScore` / `fallbackCandidate`:

- Candidates are visible focusables: a non-zero drawn rect, not disabled, not `inert`, not
  exiting. Rune's modal layer makes everything outside an open dialog `inert`, which is the
  `data-focus-trap` rule.
- A candidate must move by at least a quarter of the smaller element's size along the pressed
  axis and lie within **60°** of it. Score is distance along the travel axis plus twice the
  perpendicular drift.
- With no candidate in that cone, a second pass uses **85°** (the JS region fallback).
- **No wrapping at an edge.** A blocked press returns `false`, plays no sound and starts no
  animation. Dioxus does the same: `moveFocus` returns `false` and `dispatchAction` skips
  `uiSounds.play("navigate")`. There is no bump, shake or edge sound on either side.
- **Grid columns** are the geometry, not an index. Moving Down from a full row to a shorter row
  picks the card with the smallest vertical distance plus twice the horizontal drift, so it
  lands on the closest column; there is no remembered "desired column" in the JS and none here.
  `direction_geometry_matches_the_js_engine` and
  `down_from_row_one_col_three_lands_on_row_two_col_three` pin this down.
- **Header/footer**: Dioxus scopes each area (`data-focus-scope`, `data-focus-region`) and uses the
  ordered-region 85° pass only when the 60° pass inside the scope finds nothing. Rune searches
  every non-inert focusable geometrically with the same two cones, so leaving the grid upwards
  lands on the nearest header control and entering the grid from the header lands on the nearest
  card. Footer hints are labels, not focusables, on both sides.
- **Modal**: focus cannot leave the dialog (Rune's `El::modal`, Dioxus's focus trap). Escape
  closes it; the opener is restored (`Focusable` slot for Rune, `__wolfUiRestoreDialogOpener` in
  Dioxus).
- **Returning to a screen**: Dioxus remounts the route and focuses its first `autofocus` card;
  a dialog restores the control that opened it. Rune restores the dialog opener the same way and
  additionally remembers the last focused card per screen (`FocusState::remembered`). That is a
  deliberate product improvement (Back returns you to the card you were on); the dialog case is
  1:1.

## Focus transitions

Dioxus (Tailwind, from `tailwind.css` / `components/`):

| what | Dioxus |
| --- | --- |
| focus ring (`outline-3 outline-offset-4`) | appears instantly, no transition |
| card raise (`CardTrigger focus-visible:-top-1`) | `top` 0 → −4 pt, 200 ms `cubic-bezier(0.22,1,0.36,1)`; no scale |
| press (`active:top-0.5`) | `top` +2 pt on the same transition |
| card colours / fill / border / opacity | 200 ms `ease-out` |
| app caption (`h2 opacity-0 → group-focus-visible:opacity-100`) | no transition class: instant |

Rune:

- `theme::motion::LIFT = Spring::new(0.2, 0.0)` drives the card's `El::offset(0, -4)` lift
  (`focus::focus_lift`), 200 ms and no bounce, matching the Dioxus curve. Cards do **not** scale
  on focus; the earlier 1.02 spike scale was removed.
- `theme::motion::STATE = Spring::new(0.2, 0.0)` for colour/border/fill changes.
- The ring is painted from focus state, so it appears on the frame focus moves, like the outline.
- `press_scale(0.985)` remains on the app card (spike press feel, not a focus animation).

## Scroll-into-view

Dioxus (`scroll-animation.js`, `block: nearest` / `inline: nearest`):

1. Find the nearest ancestor that actually scrolls (`overflow` auto/scroll and content larger than
   the viewport). Only that container scrolls.
2. Read its CSS `scroll-padding` (`scroll-py-*` on the viewport).
3. If the element already fits the padded band, or it is taller and spans the whole band, leave
   the offset alone. Otherwise align the edge it crossed: top `elementTop - padding`, bottom
   `elementBottom - viewport + padding`, clamped to the content.
4. Animate with `easeOutCubic` over **220 ms** in `requestAnimationFrame`. A new reveal cancels
   the running one and starts from the current offset. Positions are content-relative, so key
   repeat retargets without jitter, and a repeat that is already visible stops the glide.

Rune (`FocusState::store` → `reveal_target` → `reveal_offset`, `focus::land`):

- The deferred element snapshot records, for every focusable, the offsets its nearest scroll
  viewport needs. Content position is `rect + scrolled`, which is stable while a glide runs;
  the current offset is `scrolled(element) - scrolled(viewport)`.
- `land` sends `Tx::scroll_to_glide(viewport, x, y, ScrollGlide::new()
  .spring(theme::motion::SCROLL).pre_jump(false))`, `SCROLL = Spring::new(0.22, 0.0)` — the
  220 ms ease-out. `pre_jump(false)` keeps a long first reveal continuous instead of cutting two
  viewports ahead.
- Screens register their viewport padding once per layout with
  `focus::set_scroll_margin(s, viewport_key, margin)`, mirroring the Dioxus `scroll-py-*` values:
  apps `24/32/40` (sm/md breakpoints), profiles `32/48`, settings image updates `16`, the demo
  grid `24`. The margin is applied to the reveal band exactly like `scroll-padding`.
- One deviation, for tall cards: when the element plus padding cannot fit the viewport, the
  padding shrinks to half the free space (Rune's own reveal clamp) so the whole card stays
  visible. The JS would let the bottom padding clip the top of such a card.
- **Re-sorts do not reveal from the old order.** Changing the apps sort re-orders keyed cards
  without moving any box, so no `on_layout` fires and the geometry snapshot still describes the
  previous order. The screen calls `focus::request_after_reorder` (focus the new first card
  without a reveal) then `scroll_to_instant(0,0)`; `focus` drops the stale rects and reads the
  new order one frame after the commit. Revealing the first card from the pre-sort snapshot was
  the real-server bug: when the snapshot was the loading skeleton (a library that landed in the
  same-size grid), the deferred reveal ran *after* the scroll-to-top and glided the grid to the
  first card's old position at the bottom. Regression tests:
  `a_pointer_press_on_the_sort_control_returns_to_the_top`,
  `enter_on_the_focused_sort_control_returns_to_the_top`,
  `the_sort_action_from_a_focused_card_returns_to_the_top`.
- After the spring settles nothing is scheduled: `--frames 150` on a static apps screen reports
  `animating frames 0 / at-rest frames 149`, and `a_settled_reveal_costs_no_frames` plus the
  screen idle tests assert no frame and no wake after a reveal.

## Proof

`/tmp/wolf-rune-proof/polish/motion/`:

- `before-apps-scroll-strip.png` / `after-apps-scroll-strip.png`: 7-column contact sheets of the
  same key script at 1000×620, every 9 frames. Before, each Down cuts the grid a whole row at the
  key frame; after, the rows travel.
- `after-apps-scroll-slow.png`: two presses sampled every 2 frames, showing the 220 ms glide.
- `before-apps-step.*.json` / `after-apps-step.*.json`: element trees around the Down at
  t=1.10 s. Before, the focused row jumps from y≈116 to y≈−336 in one frame. After, it moves
  128 → 90 → 15 → −63 → −185 → −257 → −305 → −326 over ~220 ms.
- `idle.log`, `idle-grid.log`: `animating frames 0` over 150 idle frames.
- Tests: `focus::tests::reveal_offset_matches_the_js_nearest_rule`,
  `focus_reveal_glides_for_220ms_instead_of_jumping`,
  `held_direction_retargets_the_reveal_without_jitter`, `a_settled_reveal_costs_no_frames`.
