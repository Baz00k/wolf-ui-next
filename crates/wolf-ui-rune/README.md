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
  Never block the UI thread. `api` is `None` headless; scenes use `src/dev/fixtures.rs` data instead.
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

`scripts/run.sh` builds under a lock and runs a private copy of the binary, so worktrees that
share one `CARGO_TARGET_DIR` never run each other's build.
It also sets up software Vulkan (lavapipe), so snapshots work without a GPU or display.

Register a scene in `src/dev/scenes/` for every screen/state you build (dev builds only:
`--features dev-scenes`, which `scripts/run.sh` turns on; the release image has no scenes). Prefer headless
`rune::Runtime` / `App::headless_runtime` tests for behaviour (focus moves, key/gamepad actions).

## Building blocks available (wave 1, merged)

Read the module doc comments for details; the main entry points:

- **Theme** `src/theme.rs`: `theme::palette()`, `theme::type_::*`, `theme::radius::*`, `theme::space::*`,
  `theme::motion::*`, `theme::bp::at(width, ..)` (per-breakpoint sizes), `theme::card_width(window_width, content_width, columns)`
  (both card grids use it; pass the width the grid lays out in, not the window). Never hard-code
  colours.
- **Primitives** `src/ui/`: `Button::new(..)`, `ui::card*`, `ui::card_trigger*`,
  `ui::badge`, `ui::dialog*` (Rune modal, traps focus, Escape closes), `ui::numpad`,
  `ui::progress*`, `ui::spinner`, `ui::skeleton*`, `ui::status_alert`, toasts via `s.toasts.push(tx, ..)`
  (the push asks for its entrance, so async results animate too).
  Gotcha: `.clip_rounded(..)` on a focusable element clips its own focus ring — clip an inner child instead.
- **Focus** `src/focus.rs`: geometric neighbour search over every focusable `key`. Give every
  interactive element a stable, screen-scoped key (`"apps/card/<id>"`). `focus::focus_key(s, tx, key)`
  for autofocus, `focus::on_screen_changed` after navigation, `s.focus.current()` for styling.
- **Input** `src/input/`: keys/gamepad → `input::dispatch(Action)`; `input::input_mode(s)` →
  `InputMode::{Keyboard, Pointer, Touch, Gamepad(GamepadFamily)}` for button-hint glyphs.
  Don't consume Space/Enter yourself: `focus::activate_focused` synthesises Space to press controls.
- **Domain** `src/domain/`: `Loadable<T>` / `Remote<T>`, `s.domain.*`, `load_profiles`,
  `load_apps`, `run_app_action`, `join_lobby`, `stop_lobby`, `stop_current_session`,
  `load_wolf_ui_image`, `update_wolf_ui_image`, `start_image_pull`; view models in `domain::apps`
  (`AppCardData`, `app_cards`, `sorted_apps`, `app_actions`) and `domain::profiles`. Domain code
  never touches screens, dialogs or toasts: `api.run`'s apply returns an `api::Update`, and a
  finished action's `domain::Outcome` is turned into toasts/focus/dialog changes in
  `state::react`. Live Wolf events arrive on one listener for the whole run (`domain::events`).
- **Fixtures** `src/dev/fixtures.rs`: `dev::fixtures::fill(s)` etc. — use them in your scenes and tests.
- **Images** `src/images.rs`: `images::avatar(s, cx, path, images::AVATAR, label)`,
  `images::cover(s, cx, path, images::COVER, label)`.
- **Audio** `src/audio.rs`: `audio::play(s, Sound::..)` (input::dispatch already plays nav sounds).
- `AppSpec` has ONE `setup` (`images::setup`) and ONE `poll` (`state::poll`) fn pointer.
  If you need either, chain your call inside the existing function and report it.

## Image cache

Covers and avatars persist across sessions, so a reopened Wolf UI draws them without waiting on
Wolf (which downloads every `http(s)` icon again on every request). Code: `src/image_cache.rs`
(disk) and `src/images.rs` (wiring).

- **Where.** `/home/retro/.cache/wolf-ui/images/`. Wolf bind-mounts a persistent folder at
  `/home/retro` in every app container it starts, one per paired client and app
  (`$HOST_APPS_STATE_FOLDER/<client>/<app title>/` on the host), so this needs no admin setup.
  Each Moonlight client keeps its own cache. `XDG_CACHE_HOME` (→ `$XDG_CACHE_HOME/wolf-ui`) or
  `WOLF_UI_CACHE_DIR` (→ `$WOLF_UI_CACHE_DIR/images`) override the location, e.g. to share one
  cache between clients through an extra mount.
- **Turn it off.** `WOLF_UI_IMAGE_CACHE=false` in the Wolf UI app's `env`. Wolf UI then fetches
  every icon on every open, as before.
- **What is stored.** The bytes Wolf's `get-icon` returned, one file per icon path, with the
  path and a BLAKE3 hash of the bytes in the header. Not decoded pixels: the fetch is the slow
  part (66–290 ms for a remote cover vs 0.4–10 ms to decode one off the UI thread), and bytes do
  not depend on the session's resolution.
- **Invalidation.** Wolf sends no ETag or Last-Modified, so a cached icon draws immediately and
  is then fetched once in the background (per path, per Wolf UI process) and compared by hash.
  Same bytes: nothing happens. Changed: the new cover decodes while the cached one stays on
  screen, then swaps in (no placeholder flash) and replaces the disk entry. A 404 for a local
  icon path drops the entry (the monogram shows); a 404 for a URL keeps it, because Wolf also
  answers 404 when it cannot download. A changed `icon_png_path` is a different entry.
- **Safety.** Writes go to a temp file renamed into place. A file whose header, length or hash
  does not check out is deleted and refetched. Disk IO never runs on the UI thread; nothing runs
  while idle.
- **Size.** The directory is capped at 64 MiB; after each write the least recently used entries
  (mtime, bumped on every hit) are deleted until it fits.

## Settings permissions (for admins)

Wolf UI starts with settings turned off, like the original Wolf UI: the profiles screen has no
settings cog. To let players change things from the couch, list what they may change in the
Wolf UI app's `env` in Wolf's `config.toml`:

```toml
env = [
    "WOLF_SOCKET_PATH=/var/run/wolf/wolf.sock",
    "WOLF_UI_SETTINGS=device,sounds,update",
]
```

| Name | What players get |
| --- | --- |
| `device` | Controller type, mouse speed and scroll speed for the device they are streaming to. Saved in Wolf's config for that paired client; changes apply the next time it connects. |
| `sounds` | The interface sounds switch (saved in the client's Wolf UI preferences). |
| `update` | A button that pulls the Wolf UI image Wolf is configured to run. The new image starts with the next session. |
| `pairing` | Approving new Moonlight clients by typing the PIN Moonlight shows. Anyone holding a controller in an active session can then let a new device stream from this server, so only turn this on where that is fine. |

- Names are separated by commas or spaces and are not case sensitive. Unset or empty means
  nothing: no cog, no settings page.
- The cog appears when at least one name is listed. Sections that aren't listed are not drawn
  at all (not greyed out).
- An unknown name is skipped and logged as a warning (`WOLF_UI_SETTINGS: unknown entry ...`);
  Wolf UI still starts. The enabled set is logged once at startup (`settings permissions`).
- `WOLF_UI_SETTINGS_ENABLED=true`, the older single switch, still works and means
  `device,sounds,update`. Pairing is never enabled by it: it has to be named. When
  `WOLF_UI_SETTINGS` is set, the old switch is ignored (with a warning if both are set).
- `WOLF_UI_AUTOUPDATE=true` is separate: it pulls a new Wolf UI image on startup whether or not
  `update` is listed.

### How pairing works

The settings page lists the clients waiting to pair (`GET /api/v1/pair/pending`) when it opens,
and again when Wolf's event stream reports a new request (`PairSignal`); there is no polling.
The player picks a device, types the 4-digit PIN from Moonlight on the on-screen pad (D-pad and
A, keyboard digits, mouse or touch), and presses Pair. Wolf UI sends it with
`POST /api/v1/pair/client`. Wolf accepts a PIN before checking it, so Wolf UI then watches
`GET /api/v1/clients` for a new paired client for up to 6 seconds and reports "Device paired"
or "Pairing didn't finish" (almost always a wrong PIN; Moonlight then has to start over).
