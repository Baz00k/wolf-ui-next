# Wolf UI Next

A lightweight, modern launcher for [Wolf](https://github.com/games-on-whales/wolf), shown when a Moonlight streaming session starts.

Wolf UI Next is a drop-in replacement for the [original Wolf UI](https://github.com/games-on-whales/wolf-ui), rebuilt in Rust with [Rune](https://github.com/anomalyco/rune).

![Wolf UI profile selection screen](docs/images/profiles.png)

![Wolf UI app selection screen](docs/images/apps.png)

## Features

- Lower resource usage
- Modern, responsive UI for TVs, handhelds, and desktops
- Gamepad, keyboard, mouse, and touch navigation
- Drop-in replacement for the original Wolf UI container

## Configuration

In your Wolf `config.toml`, replace the existing Wolf UI app image with `ghcr.io/baz00k/wolf-ui-next:edge`. The `-fedora` tags, for example `ghcr.io/baz00k/wolf-ui-next:edge-fedora`, remain as aliases for the same image. A minimal app configuration looks like this:

```toml
[[profiles.apps]]
title = "Wolf UI"
start_virtual_compositor = true

    [profiles.apps.runner]
    type = "docker"
    name = "Wolf-UI"
    image = "ghcr.io/baz00k/wolf-ui-next:edge"
    devices = []
    ports = []
    mounts = [
        "/var/run/wolf/wolf.sock:/var/run/wolf/wolf.sock"
    ]
    env = [
        "GOW_REQUIRED_DEVICES=/dev/input/event* /dev/dri/* /dev/nvidia*",
        "WOLF_SOCKET_PATH=/var/run/wolf/wolf.sock",
        "WOLF_UI_AUTOUPDATE=false"
    ]
```

Keep any additional devices, mounts, or Docker options from your current Wolf UI configuration. Restart Wolf after editing the file, then launch **Wolf UI** from Moonlight.

See the [Wolf configuration guide](https://games-on-whales.github.io/wolf/stable/user/configuration.html) for the complete app configuration format.

## Environment Variables

Set these in the Wolf UI app's `env` in Wolf's `config.toml`. Unset means the default.

| Variable                   | Default                       | Purpose                                                                                           |
| -------------------------- | ----------------------------- | ------------------------------------------------------------------------------------------------- |
| `WOLF_SOCKET_PATH`         | `/var/run/wolf/wolf.sock`     | Path to Wolf's Unix socket.                                                                       |
| `WOLF_API_BASE_URL`        | unset                         | Use Wolf's HTTP API instead of the Unix socket, for example `http://wolf:8080`.                   |
| `WOLF_UI_SETTINGS`         | unset (no settings)           | Settings sections players may use, separated by commas or spaces. See [Settings](#settings).      |
| `WOLF_UI_SETTINGS_ENABLED` | `false`                       | Older single switch: `true` means `device,sounds,update`. Ignored when `WOLF_UI_SETTINGS` is set. |
| `WOLF_UI_AUTOUPDATE`       | `false`                       | Pull the Wolf UI image at startup. Independent of the `update` setting.                           |
| `WOLF_UI_IMAGE_CACHE`      | `true`                        | Keep app and profile icons on disk between sessions.                                              |
| `WOLF_UI_CACHE_DIR`        | `$XDG_CACHE_HOME/wolf-ui`     | Icon cache root; icons are stored in `<dir>/images`.                                              |
| `XDG_CACHE_HOME`           | `/home/retro/.cache`          | Base for the icon cache when `WOLF_UI_CACHE_DIR` is unset.                                        |
| `XDG_CONFIG_HOME`          | `/home/retro/.config`         | Base for `wolf-ui/preferences.json`.                                                              |
| `GAMESCOPE_WIDTH`          | provided by Wolf, else `1920` | Initial window width in pixels.                                                                   |
| `GAMESCOPE_HEIGHT`         | provided by Wolf, else `1080` | Initial window height in pixels.                                                                  |
| `WOLF_SESSION_ID`          | provided by Wolf              | Identifies the current session; device settings and End session need it.                          |
| `WOLF_VIDEO_BUFFER_CAPS`   | provided by Wolf              | Carries the current stream's video buffer capabilities when creating a lobby.                     |
| `RUST_LOG`                 | `wolf_ui=info,wolf_ui_core=info,wolf_api=info` | Controls application log filtering.                                                |

Switches accept `1`/`true`/`yes`/`on` and `0`/`false`/`no`/`off` in any case. Anything else means the default.

### Settings

Settings are off by default and the profiles screen shows no settings button. Grant sections one at a time:

```toml
env = [
    "WOLF_SOCKET_PATH=/var/run/wolf/wolf.sock",
    "WOLF_UI_SETTINGS=device,sounds,update",
]
```

| Name      | What players get                                                                                                       |
| --------- | ---------------------------------------------------------------------------------------------------------------------- |
| `device`  | Controller type, mouse speed and scroll speed for this paired client. Saved in Wolf's config; applies on next connect. |
| `sounds`  | The interface sounds switch, saved in `preferences.json`.                                                              |
| `update`  | A button that pulls the Wolf UI image. The new image starts with the next session.                                     |
| `pairing` | Approve new Moonlight clients by typing the PIN Moonlight shows.                                                       |

Names are case-insensitive. Unknown names are skipped with a warning, and the enabled set is logged at startup. An empty `WOLF_UI_SETTINGS` means no settings and does not fall back to `WOLF_UI_SETTINGS_ENABLED`. Pairing is only enabled by its own name.

### Persistent files

The container runs as root, so its `$HOME` is lost when the session ends. Wolf UI keeps its files under Wolf's persistent `/home/retro` mount instead:

- `/home/retro/.config/wolf-ui/preferences.json`: player preferences (currently the interface sounds switch).
- `/home/retro/.cache/wolf-ui/images`: cached icons, capped at 64 MiB with least-recently-used eviction. A cached icon shows at once and is refreshed in the background.

## Development

Linux development needs [rustup](https://rustup.rs/), Docker, [mise](https://mise.jdx.dev/), `jq`, a Wayland or X11 session, and these Debian/Ubuntu packages:

```bash
sudo apt-get install build-essential libudev-dev pkg-config
mise run dev
mise run check
```

`mise run dev` starts a seeded Wolf in Docker and runs Wolf UI against it. See [development.md](docs/development.md) for snapshots, fixtures, external Wolf instances and production-container testing.

## Related Projects

- [Wolf](https://github.com/games-on-whales/wolf)
- [Original Wolf UI](https://github.com/games-on-whales/wolf-ui)
- [GoW Collection](https://github.com/Baz00k/gow-collection) - a growing set of ready-to-use Docker images for Wolf apps such as Steam, Prism Launcher, and Eden.
