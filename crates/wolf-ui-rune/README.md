# wolf-ui-rune — Rune spike for issue #45

A throwaway-quality rewrite of `crates/wolf-ui` (Dioxus + WebKitGTK) on
[Rune](https://github.com/anomalyco/rune) to measure whether a GPU-native UI is worth it.
Code quality is secondary; **working behaviour, idle cost and proof** are what matter.

It is a standalone Cargo workspace (Rune's pinned deps conflict with Dioxus's lockfile), excluded
from the root workspace. Run every cargo command from `crates/wolf-ui-rune/`.

## Must-read references

- The product spec is the existing app: `../wolf-ui/src/**` (Rust) and `../wolf-ui/assets/*.js`,
  `../wolf-ui/tailwind.css`, `../wolf-ui/docs/focus-navigation.md`, root `AGENTS.md`.
- Rune source at the pinned rev is checked out read-only at `/tmp/rune-research/rune`
  (if missing: `git clone https://github.com/anomalyco/rune /tmp/rune-research/rune && git -C /tmp/rune-research/rune checkout 35244aa0bb7c02251a071d966881741c55d17c58`).
  Start with `crates/rune/README.md`, `examples/hello`, `examples/fetch`, `examples/todo`,
  `examples/settings`. Grep the source for exact APIs instead of guessing.

## Architecture

- One `State` (`src/state.rs`), one `view` (`src/screens/mod.rs` routes on `State::screen`).
- Each feature owns **its own sub-state struct and files** (see `OWNER:` comments). Do not
  restructure other owners' files; add the minimum wiring line if you must and say so in your report.
- Async Wolf API: `state.api` (`src/api.rs`) — `api.run(|c| async move { c.profiles().list().await }, |s, tx, res| ...)`.
  Never block the UI thread. `api` is `None` headless; scenes use `src/fixtures.rs` data instead.
- Services (API, gamepad, audio) start in `state::start_services` after the first frame.
- Idle must cost nothing: no polling timers, `poll` returns `true` only when state changed.
- Focus: exactly one focus system (`src/focus.rs`). Gamepad, arrows, keyboard, mouse and touch
  must all work.

## Building, snapshots and proof of work

```sh
scripts/run.sh --list-scenes
scripts/run.sh --snap /tmp/wolf-rune-proof/<you>/x.png --scene <scene> --size 1280x720
scripts/run.sh --tree /tmp/wolf-rune-proof/<you>/x.json --scene <scene> --settle
scripts/run.sh --script some.json --frames 30 --every 5 --strip /tmp/wolf-rune-proof/<you>/strip.png
cargo test
```

`scripts/run.sh` builds under a lock and runs a private copy of the binary — parallel worktrees
share one target dir (`.cargo/config.toml`), so never run `target/debug/wolf-ui-rune` directly.
It also sets up software Vulkan (lavapipe), so snapshots work without a GPU or display.

Register a scene in `src/scenes.rs` for every screen/state you build. Prefer headless
`rune::Runtime` / `App::headless_runtime` tests for behaviour (focus moves, key/gamepad actions).

## Building blocks available (wave 1, merged)

Read the module doc comments for details; the main entry points:

- **Theme** `src/theme.rs`: `theme::palette()`, `theme::type_::*`, `theme::radius::*`, `theme::space::*`,
  `theme::motion::*`, `theme::bp::at(width, ..)` (per-breakpoint sizes), `theme::card_width(window_width, content_width, columns)`
  (both card grids use it; pass the width the grid lays out in, not the window). Never hard-code
  colours.
- **Primitives** `src/ui/`: `Button::new(..)`, `ui::card*`, `ui::card_trigger*`,
  `ui::badge`, `ui::dialog*` (Rune modal, traps focus, Escape closes), `ui::numpad`,
  `ui::progress*`, `ui::spinner`, `ui::skeleton*`, `ui::status_alert`, toasts via `s.toasts.push(..)`.
  Gotcha: `.clip_rounded(..)` on a focusable element clips its own focus ring — clip an inner child instead.
- **Focus** `src/focus.rs`: geometric neighbour search over every focusable `key`. Give every
  interactive element a stable, screen-scoped key (`"apps/card/<id>"`). `focus::focus_key(s, tx, key)`
  for autofocus, `focus::on_screen_changed` after navigation, `s.focus.current()` for styling.
- **Input** `src/input/`: keys/gamepad → `input::dispatch(Action)`; `input::input_mode(s)` →
  `InputMode::{Keyboard, Pointer, Touch, Gamepad(GamepadFamily)}` for button-hint glyphs.
  Don't consume Space/Enter yourself: `focus::activate_focused` synthesises Space to press controls.
- **Domain** `src/domain/`: `Loadable<T>`, `s.domain.*`, `load_profiles`, `open_profile_apps`,
  `close_profile_apps`, `run_app_action`, `join_lobby`, `stop_lobby`, `stop_current_session`,
  `load_wolf_ui_image`, `update_wolf_ui_image`, `start_image_pull`; view models in `domain::apps`
  (`AppCardData`, `app_cards`, `sorted_apps`, `app_actions`) and `domain::profiles`.
- **Fixtures** `src/fixtures.rs`: `fixtures::fill(s)` etc. — use them in your scenes.
- **Images** `src/images.rs`: `images::avatar(s, cx, path, images::AVATAR, label)`,
  `images::cover(s, cx, path, images::COVER, label)`.
- **Audio** `src/audio.rs`: `audio::play(s, Sound::..)` (input::dispatch already plays nav sounds).
- `AppSpec` has ONE `setup` (`images::setup`) and ONE `poll` (`ui::toast::poll`) fn pointer.
  If you need either, chain your call inside the existing function and report it.
