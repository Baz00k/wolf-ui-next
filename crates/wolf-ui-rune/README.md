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
