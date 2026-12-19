# Development

```bash
mise run dev
mise run check
```

`mise run dev` starts Wolf in Docker and runs Wolf UI against it with `cargo run`. The development Wolf has access to the host Docker daemon.

Wolf UI is Wayland-only, as it is inside Wolf's compositor: run it from a Wayland session. There is no X11 fallback.

`mise run check` is exactly what CI runs: formatting, clippy with and without the `dev-scenes` feature, tests and rustdoc, all with warnings as errors.

Local development is detached from Moonlight; launching apps and session controls will not work as it requires the production-container workflow.

A Rune build is large. With several worktrees, point `CARGO_TARGET_DIR` at one directory outside them to share build artifacts.

## Wolf configuration

Wolf configuration is pre-seeded from `dev/wolf/config.toml` and the icons in `dev/wolf/icons`. It contains profiles that cover multiple edge cases.

You can run `mise run wolf-reset` to recreate Wolf state. Use `mise run wolf-logs` for startup errors.

## Scenes and snapshots

`mise run scene` builds Wolf UI with the `dev-scenes` feature and runs a headless scene from fixture data, with no Wolf needed:

```bash
mise run scene -- --list-scenes
mise run scene -- --snap /tmp/wolf-ui.png --scene profiles --size 1280x720 --settle
mise run scene -- --snap /tmp/wolf-ui-4k.png --scene profiles --size 1920x1080 --scale 2
```

- `--scene <name>` picks a scene from `--list-scenes`.
- `--size <width>x<height>` sets the logical window size; `--scale <factor>` the device pixel scale.
- `--settle` settles layout before each captured frame.

The binary runs from a private copy under a build lock, so worktrees sharing a target directory never run each other's build. If `~/.local/lavapipe/env.sh` exists it is sourced first, for software Vulkan on machines without a GPU.

## Fixtures

Scenes and tests use the dev Wolf as their data: `dev/wolf/profiles.json` is the `GET /api/v1/profiles` response for `dev/wolf/config.toml`, and the icons come from `dev/wolf/icons`. After changing the dev Wolf config, run `mise run wolf-reset` and then `mise run update-fixtures` to recapture it, and review the diff.

## Other Wolf instances

```bash
WOLF_SOCKET_PATH=/path/to/wolf.sock mise run serve
WOLF_API_BASE_URL=http://host:port mise run serve
```

## Production container

Production testing requires a GPU, `/dev/uinput`, `/dev/uhid`, and Moonlight:

```bash
mise run prod
```

This command builds a local `wolf-ui-next` Docker image and runs it alongside Wolf. This is the only way to test the full featureset of Wolf UI.

Add the development host in Moonlight, pair it, and launch **Wolf UI**.

You can override the GPU with `WOLF_RENDER_NODE=/dev/dri/renderD129 mise run prod`.

Stop Wolf with `mise run wolf-down`.

## API schema updates

Run `mise run update-schema` to download the pinned Wolf schema and regenerate the Rust API types. Review and adapt callers to schema changes, then run `mise run check`.

## Updating Rune

Rune is pinned by git revision. Change it on both `rune` entries in `crates/wolf-ui/Cargo.toml` (`[dependencies]` and the test-only `[dev-dependencies]`; they must name the same commit, and Rune needs no `[patch.crates-io]` entries), then update `Cargo.lock` and run `mise run check`.
