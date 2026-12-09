# wolf-ui-rune

Wolf UI is the launcher shown at the start of a Moonlight stream. It lists the profiles and
games Wolf serves, starts lobbies, pairs new clients and ends the session. This crate is the
launcher built on [Rune](https://github.com/anomalyco/rune), a Rust UI toolkit that draws
through wgpu instead of a webview.

## How it runs

Wolf UI always runs inside Wolf's own Wayland compositor, as one fullscreen, borderless window
per stream. There is no X11 path and no window decoration.

- `Dockerfile` builds the app from this crate (a standalone Cargo workspace with a `../wolf-api`
  path dependency), so build from the repository root:
  `docker build -f crates/wolf-ui-rune/Dockerfile -t wolf-ui-rune:dev .`
- The image uses the Games on Whales `base-app` image, installs the Rune runtime libraries
  (Vulkan loader, Mesa, libudev, libwayland-client, libxkbcommon, PulseAudio/ALSA clients), and
  puts the binary at `/opt/wolf-ui/wolf-ui`.
- `container-overlay/opt/gow/startup-app.sh` is the entrypoint. It sources Wolf's `launch-comp.sh`
  and runs `launcher ./wolf-ui` from `/opt/wolf-ui`.
- The app reads the session resolution from `GAMESCOPE_WIDTH`/`GAMESCOPE_HEIGHT`, opens
  `/var/run/wolf/wolf.sock`, and starts its services after the first frame.
- The image runs as root, so `$HOME` is `/root` and dies with the container. Anything that must
  survive a session goes under Wolf's persistent `/home/retro` mount instead.

## Configuration

Every value is read from the environment of the Wolf UI app container. Unset means the default.

| Variable | Default | Effect |
| --- | --- | --- |
| `WOLF_SOCKET_PATH` | `/var/run/wolf/wolf.sock` | Wolf API Unix socket. Read by `wolf-api`. |
| `WOLF_API_BASE_URL` | unset (Unix socket) | When set to a non-empty HTTP URL, use TCP with that base URL instead of the socket. |
| `GAMESCOPE_WIDTH` | `1920` | Initial window width, in pixels. Must parse as a positive number. |
| `GAMESCOPE_HEIGHT` | `1080` | Initial window height, in pixels. |
| `WOLF_SESSION_ID` | unset | The Moonlight session this UI belongs to. Needed for device settings and End session; without it those report that no session is running. |
| `WOLF_VIDEO_BUFFER_CAPS` | empty | Forwarded as `video_producer_buffer_caps` when creating a lobby. |
| `WOLF_UI_SETTINGS` | unset (none) | Comma- or space-separated settings grants. See below. |
| `WOLF_UI_SETTINGS_ENABLED` | `false` | Older single switch. `true` means `device,sounds,update`; ignored when `WOLF_UI_SETTINGS` is set. |
| `WOLF_UI_AUTOUPDATE` | `false` | Pull the Wolf UI image at startup. Independent of the `update` grant. |
| `WOLF_UI_IMAGE_CACHE` | `true` | `false`/`0`/`no`/`off` disables the persistent image cache. |
| `WOLF_UI_CACHE_DIR` | `$XDG_CACHE_HOME/wolf-ui`, else `/home/retro/.cache/wolf-ui` | Image cache root; images go in `<dir>/images`. |
| `XDG_CACHE_HOME` | unset → `/home/retro/.cache` | Base for the image cache when `WOLF_UI_CACHE_DIR` is unset. |
| `XDG_CONFIG_HOME` | unset → `/home/retro/.config` | Base for `preferences.json`. |
| `RUST_LOG` | `wolf_ui_rune=info,wolf_api=info` | `tracing-subscriber` filter. |

Flags accept `1`/`true`/`yes`/`on` or `0`/`false`/`no`/`off`, any case, with surrounding spaces
ignored. Anything else falls back to the default.

### Settings permissions

Settings are off by default: the profiles screen has no settings cog. The admin grants
capabilities in the Wolf UI app's `env` in Wolf's `config.toml`:

```toml
env = [
    "WOLF_SOCKET_PATH=/var/run/wolf/wolf.sock",
    "WOLF_UI_SETTINGS=device,sounds,update",
]
```

| Token | What players get |
| --- | --- |
| `device` | Controller type, mouse speed and scroll speed for this paired client. Saved in Wolf's config and applied the next time it connects. |
| `sounds` | The interface sounds switch, saved in `preferences.json`. |
| `update` | A button that pulls the Wolf UI image. The new image starts with the next session. |
| `pairing` | Approve new Moonlight clients by typing the PIN Moonlight shows. |

- With no token the cog and the Settings route are absent. With at least one token the cog
  shows, and only the granted sections are drawn.
- Names are case-insensitive and separated by commas or spaces. Unknown names are skipped with a
  warning; the enabled set is logged once at startup (`settings permissions`).
- `WOLF_UI_SETTINGS_ENABLED=true` still works and means `device,sounds,update`. Pairing is only
  ever enabled by its own name. An empty `WOLF_UI_SETTINGS` is an explicit none and does not
  fall back to the old switch.

### Persistent paths

- Preferences: `$XDG_CONFIG_HOME/wolf-ui/preferences.json`, else
  `/home/retro/.config/wolf-ui/preferences.json`. One small JSON object (`{"ui_sounds": true}`),
  read once when services start and written only when a preference changes.
- Images: `$WOLF_UI_CACHE_DIR/images`, else `$XDG_CACHE_HOME/wolf-ui/images`, else
  `/home/retro/.cache/wolf-ui/images`. The raw bytes Wolf returns are stored, one file per icon
  path, capped at 64 MiB with least-recently-used eviction. A cached icon draws immediately and
  is revalidated in the background; a corrupt or torn entry is dropped and refetched.

## Architecture

| Path | What lives there |
| --- | --- |
| `src/main.rs` | Entry point, window setup, the app spec and the root view. |
| `src/state.rs` | The single `State`, the one `poll` hook, `react` (finished outcome → UI), and service startup. |
| `src/env.rs` | Environment flags and the persistent-directory rule. |
| `src/permissions.rs` | Settings grants and the `WOLF_UI_SETTINGS` parser. |
| `src/preferences.rs` | The preferences file. |
| `src/api.rs` | Bridge between the tokio Wolf client and Rune's UI thread (`run`, `spawn`, `Update`, `commit`). |
| `src/domain/` | Product logic: loads, app and lobby actions, pairing, device settings, image pulls. |
| `src/screens/` | The routed screens (profiles, apps, settings), navigation, back/menu/page handling. |
| `src/shell/` | App frame: header, footer hints, safe area, dialog stacking. |
| `src/dialogs/` | Every modal flow (app actions, lobby actions, PIN pads, pickers, End session). |
| `src/focus.rs` | The one spatial focus system. |
| `src/input/` | Keyboard, gamepad, pointer and touch input, key repeat, input mode. |
| `src/ui/` | Shared primitives: buttons, cards, badges, list rows, dialogs, toasts, progress, numpad. |
| `src/theme.rs` | Design tokens, bundled fonts and the 1920×1080 design-point scale. |
| `src/images/` | Icon/cover fetching, decoding and cache wiring. |
| `src/image_cache.rs` | The on-disk image cache. |
| `src/audio.rs` | UI sounds. |
| `src/dev/` | Headless scenes, fixtures and showcase screens (tests and `dev-scenes` only). |
| `src/mock_wolf.rs` | Stand-in Wolf API for tests. |
| `src/background_tests.rs`, `src/integration_tests.rs`, `src/live_tests.rs`, `src/parity_tests.rs` | Background, end-to-end, live-Wolf and parity tests. |

### Data flow

1. Keyboard, gamepad, pointer and touch events become an `input::Action`.
2. `input::dispatch` routes it: directions to `focus::move_focus`, Confirm to
   `focus::activate_focused`, Back/Menu/Page to `screens`.
3. A screen calls a `domain` function (`load_apps`, `run_app_action`, `join_lobby`,
   `save_device_choice`, `submit_pin`, …). Domain code never touches screens, dialogs or toasts.
4. Async work runs on the tokio runtime. Its result is applied on the UI thread and returns an
   `api::Update`: `Unchanged`, `Changed`, or `Done(Outcome)`.
5. `api::commit` turns `Done` into `state::react`, which decides the toast, focus move and dialog
   change. Only an update that changes something the view reads rebuilds and redraws.

### Events and background work

- One Wolf event-stream listener runs for the whole process. Lobby lists stay current on every
  screen, pairing requests refresh while Settings is open, and the apps screen learns when this
  session joined a lobby. After a dropped stream it reconnects and resyncs the lobby list (and
  pending pair requests while Settings is open). Keepalives wake the tokio thread, not the UI.
- `state::start_services` runs once, after the first frame: it starts the tokio runtime, the
  gamepad reader, the key-repeat worker, audio, loads preferences and starts the event listener.
- The apps screen refreshes its library every 15 seconds only while it is showing and the player
  can see it. The timer stops in a lobby or while the window is hidden, and refreshes once on
  return if the deadline passed. There is no polling while idle.
- Image decodes run on Rune's decoder threads and wake the window when they land. Image pulls run
  through the API bridge and report progress.

### Focus

There is one focus state shared by every input. Focusable elements carry stable, screen-scoped
keys (`apps/card/<id>`), and arrow/D-pad movement is a geometric nearest-neighbour search over
their drawn rectangles. Focus is trapped inside an open modal. A pointer press, a touch tap and a
moving mouse all update the same focus, so the next direction continues from what the user last
touched. Entering a screen restores the control the user left there, or its first entry control
once the data has laid out.

## Development

This crate is its own Cargo workspace. Run commands from `crates/wolf-ui-rune/`.

Use one `CARGO_TARGET_DIR` outside the worktrees so builds are shared:

```sh
export CARGO_TARGET_DIR=/home/dev/.cache/wolf-ui-rune-target
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo clippy --all-targets --locked --features dev-scenes -- -D warnings
cargo test --locked
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --document-private-items --locked
```

### Snapshots and scenes

`scripts/run.sh` builds with `dev-scenes`, then runs a private copy of the binary under a build
lock. Worktrees can share a target directory without running each other's build. It also sets up
software Vulkan (lavapipe) when no GPU or display is present.

```sh
scripts/run.sh --list-scenes
scripts/run.sh --snap /tmp/wolf-ui.png --scene profiles --size 1280x720
scripts/run.sh --snap /tmp/wolf-ui-4k.png --scene profiles --size 1920x1080 --scale 2
scripts/run.sh --snap /tmp/wolf-ui-settled.png --scene apps --size 1280x720 --settle
```

- `--scene <name>` picks a scene from `--list-scenes`.
- `--size <width>x<height>` sets the logical window size.
- `--scale <factor>` sets the device pixel scale. Snapshots are written at that scale.
- `--settle` settles layout callbacks and the app's settle-ready state before each captured
  frame.

Scenes live in `src/dev/scenes/`. Each one is a name plus a function that fills `State` with
fixture data, with no network. The `dev-scenes` feature includes them for local builds and
snapshots; tests always compile them and the release image never includes them.

`src/mock_wolf.rs` is a stand-in Wolf API for tests: plain HTTP on a loopback port, fixture bodies,
a request log and a server-sent event stream the test can push to. Tests use it through
`Api::with_client` to prove request counts, idle behaviour and event handling.

### Updating Rune

Rune is pinned by git revision in `Cargo.toml`. The current revision is
`554c6fd612efe7aaf74118b2cc256e5b63cd0b98`. To bump it:

1. Change the revision on `rune` and `rune-media`.
2. Change the revision on all four `[patch.crates-io]` entries (`winit`, `parley_engine`,
   `wgpu-hal`, `naga`). They must match the same commit.
3. Update `Cargo.lock` and run the check commands above.

The revision in the code and the one in `Cargo.toml` must stay identical.
