# Development

```bash
mise run dev
mise run check
```

`mise run dev` starts Wolf in Docker and runs Wolf UI against it with `cargo run`. The development Wolf has access to the host Docker daemon.

`mise run dev` opens a window on Wayland or X11. In production Wolf UI always runs inside Wolf's Wayland compositor.

`mise run check` is exactly what CI runs: formatting, clippy with and without the `dev-scenes` feature, tests and rustdoc, all with warnings as errors.

Local development is detached from Moonlight; launching apps and session controls will not work as it requires the production-container workflow.

A Rune build is large. With several worktrees, point `CARGO_TARGET_DIR` at one directory outside them to share build artifacts.

Icons are Heroicons v2 solid 20 from `icondata_hi`; add a new one as a `pub static` line in `src/ui/icon.rs`.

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

Rune is pinned by git revision in `crates/wolf-ui/Cargo.toml`. Change the revision, update `Cargo.lock` and run `mise run check`.

Wolf UI builds Rune with `default-features = false` and an explicit feature list, and Rune gates parts of its renderer behind default features. A missing one still compiles and then draws a broken app. Read Rune's `[features]` changes in every bump.

Features that change what Wolf UI draws, so never drop them: `uber-shaders` (without it the GPU renderer skips images, shapes and shadows), `layer-effects` (offscreen layers: `layer_opacity`, backdrop blur), `retained-paint` and `partial-damage` (no full repaint every frame), `cpu-boot` (first frame before the GPU is up, CPU painting on GPU-less hosts), `tt-hinting` and `autohint` (crisp text), and the cover decoders.

Release, `mise run dev`, tests and scenes all build the same Rune features (`dev-scenes` adds only Rune's tooling), so both show what the release build draws. After a bump, compare `mise run scene` snapshots and check their output for `wolf_ui::rune` warnings (Rune's runtime diagnostics, such as a degraded renderer, are logged under that target).
