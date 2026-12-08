# Measurements — Rune spike vs the Dioxus + WebKitGTK app (issue #45)

Evidence for the "Prepare now → Measure the current build inside the container" task and the spike's
"same measurements as the baseline above" + "Docker build time and the size of the final image"
checks. Every number below comes from `scripts/measure.sh` on the container images built by
`crates/wolf-ui-rune/Dockerfile` and the root `Dockerfile`.

Raw output and screenshots: `/tmp/wolf-rune-proof/measure/` (per-run `.md`, `raw-*/` samples,
`frames-*/` PNGs, build logs).

> **Read the caveats before quoting these numbers.** This host has no GPU available to containers,
> so both apps run on software rendering, and the Rune app at this commit still renders placeholder
> screens. The ratios are useful; the absolute numbers are not the production numbers.

## What is measured

| metric | how |
| --- | --- |
| All processes in the container | `docker exec` scans `/proc/<pid>/smaps_rollup` (`Pss:`/`Rss:`) and `/proc/<pid>/status` (`Threads:`) for every PID inside the container. Summed per process, shown per process. |
| Idle CPU | Whole-container `cgroup v2 /sys/fs/cgroup/cpu.stat` `usage_usec` delta over exactly one 60 s window, read by a single `docker exec … sleep 60`. Sampling never runs concurrently with the window, so the harness does not inflate its own number. |
| Launch → first window | Host-side poll of the compositor's `swaymsg -t get_tree` until a mapped `xdg_shell` toplevel exists. Includes the image entrypoint (`/entrypoint.sh` → `/opt/gow/startup.sh` → `launcher`). |
| Launch → first frame with content | The headless compositor screencopies (`grim`) in a tight loop; the first frame where >0.01 % of pixels are brighter than 5 % grey is "visible content". Resolution ~1 screencopy round trip (~50–150 ms). |
| Rune launch marks | `RUNE_READY_DIR` makes Rune write `{"ready_ms": …}` once `on_ready` returns; `ready_ms` counts from process start (Rune's own `process_age`). |
| Build time | `docker build` wall clock; cold = `docker builder prune --filter type=exec.cachemount` + `docker build --no-cache`, warm = one source line changed with dependency caches and layers present. |
| Image size | `docker image inspect .Size` (uncompressed layer sum). |

### The harness does not put the compositor in the measured container

The app need a Wayland display but Wolf/Moonlight is not running for the harness, so
`scripts/measure-compositor.Dockerfile` builds a sidecar image (base-app + `grim` + `jq`) that runs
wlroots' headless backend through `sway` at 1280×720 with the pixman renderer, plus a session
`dbus-daemon` on the shared `XDG_RUNTIME_DIR`. The measured container only gets the Wayland socket,
exactly like production where Wolf owns the compositor. Neither sway's ~40 MiB nor grim's CPU
appears in the app container's numbers.

## Environment

| | |
| --- | --- |
| CPU | AMD Ryzen 9 9955HX, 16 cores visible to this VM (`nproc` = 16) |
| RAM | 48 GiB |
| Kernel | 7.0.14-32-pve (Proxmox VM) |
| GPU | NVIDIA (PCI 10DE:2D30) present on the host, **not exposed to containers** (no `nvidia` Docker runtime). Containers see no usable DRM device. |
| Rendering in the container | software: Mesa llvmpipe (GL) / lavapipe (Vulkan). Rune's README says an app stays on `CpuPainter` at idle when only a software adapter exists, so this measures its CPU renderer, not its GPU renderer. |
| Docker | 29.10.1, BuildKit, runc (cgroup v2) |
| Base image | `ghcr.io/games-on-whales/base-app:edge` (Ubuntu 25.04, 1,240,832,920 B = 1183 MiB), already local; pulling it is not part of the build times |
| Wolf API | the dev Wolf from `dev/compose.yml` was running; `/tmp/sockets/wolf.sock` mounted read-only at the same path. Both apps logged `Wolf API client connecting via Unix socket` and the Dioxus screenshot shows the real seeded profiles (Alice / Bob / Test Ball). |

## Reproduce

```sh
# 1. Build the compositor sidecar once (context = repo root).
docker build -f crates/wolf-ui-rune/scripts/measure-compositor.Dockerfile \
  -t wolf-ui-measure-compositor:dev .

# 2. Build the images. Context = repo root for both.
docker build -t wolf-ui-next:dev .                                   # Dioxus baseline
docker build -f crates/wolf-ui-rune/Dockerfile -t wolf-ui-rune:dev . # Rune

# 3. Measure (starts its own compositor, cleans up after itself).
crates/wolf-ui-rune/scripts/measure.sh wolf-ui-next:dev dioxus-baseline
crates/wolf-ui-rune/scripts/measure.sh wolf-ui-rune:dev rune-scaffold

# Optional: MEASURE_SECONDS / MEASURE_SETTLE / MEASURE_OUT / MEASURE_TIMEOUT.
```

## Results (60 s idle sample after 15 s settle)

Both runs on the same host, same compositor, same 1280×720 headless output, same Wolf socket.

| metric | Dioxus + WebKitGTK (`wolf-ui-next:dev`) | Rune (`wolf-ui-rune:dev`) | Rune vs baseline |
| --- | ---: | ---: | ---: |
| image size | 1529.3 MB (1458 MiB) | 1305.4 MB (1245 MiB) | **−213 MiB** |
| image delta over base | +275 MiB | +62 MiB | |
| processes in container | 3 | 1 | |
| total PSS, all processes | **434.6 MiB** | **143.1 MiB** | **−67 %** |
| total RSS (shared pages double-counted) | 610.8 MiB | 157.6 MiB | −74 % |
| peak total PSS (startup / settled / end) | 435.6 MiB | 143.9 MiB | −67 % |
| threads | 133 | 50 | −62 % |
| idle CPU, 60 s | 0.812 s = 1.35 % of one core | 0.011 s = 0.02 % of one core | **≈ −98 %** |
| launch → first mapped window | 0.32 s | 0.50 s | +0.18 s |
| launch → first visible content frame | 0.48 s | 0.55 s | +0.07 s |
| Rune `ready_ms` (process start → `on_ready`) | — | 87 ms | |

Run-to-run ranges observed on this host (4 runs each): Dioxus PSS 432–437 MiB, idle CPU
0.81–1.08 s / 60 s, first content 0.48–0.80 s; Rune PSS 141–143 MiB, idle CPU 0.010–0.011 s / 60 s,
first content 0.46–0.83 s. Treat differences under ~5 % as noise.

### Per-process breakdown (end of the 60 s window)

Dioxus + WebKitGTK:

| process | PID | PSS MiB | RSS MiB | threads | CPU % of one core |
| --- | ---: | ---: | ---: | ---: | ---: |
| `wolf-ui` (GTK app + tao/wry) | 1 | 117.5 | 190.4 | 65 | 0.061 |
| `WebKitWebProces` (renderer) | 137 | 281.8 | 354.4 | 56 | 1.220 |
| `WebKitNetworkPr` (network) | 136 | 35.3 | 66.0 | 12 | 0.000 |
| **total** | | **434.6** | **610.8** | **133** | **≈1.28** |

Rune:

| process | PID | PSS MiB | RSS MiB | threads | CPU % of one core |
| --- | ---: | ---: | ---: | ---: | ---: |
| `wolf-ui` (single process) | 1 | 143.1 | 157.6 | 50 | 0.005 |
| **total** | | **143.1** | **157.6** | **50** | **≈0.005** |

There is no `WebKitGPUProcess` in the baseline because WebKit only spawns it on a GPU path; under
software GL there are three processes, not four.

## Build time and image size

| | cold build | warm build (one source line changed) | final image |
| --- | ---: | ---: | ---: |
| Dioxus (`wolf-ui-next:dev`) | **149 s** | **25 s** | 1529.3 MB |
| Rune (`wolf-ui-rune:dev`) | **143 s** | **4 s** (app crate compile 2.85 s) | 1305.4 MB |

Method: `docker builder prune --filter type=exec.cachemount -f` then `docker build --no-cache` for
cold; immediately after, append one comment line to the app's `main.rs`, build, revert, rebuild.
The Rune warm build only recompiles `wolf-ui-rune` because the Dockerfile caches the Rune dependency
graph from a stub `main.rs` layer (`cargo build` of all dependencies) before copying the real
sources. That is the number that matters while iterating on screens; the Dioxus image re-runs
`cargo chef cook` + `dx build` and costs ~25 s per change.

Both images ship the same GoW entrypoint (`container-overlay/opt/gow/startup-app.sh` →
`/opt/wolf-ui`, `launcher ./wolf-ui`), so they are drop-in interchangeable under Wolf. The Rune
runtime drops `libwebkit2gtk-4.1`, `libayatana-appindicator3`, the Dioxus CLI and the WebKit helper
wrapper; its binary (`ldd`) links only `libc`, `libm`, `libgcc_s` — `libwayland-client`,
`libxkbcommon` and the Vulkan loader are `dlopen`ed. The runtime stage adds the 44.7 MB stripped
binary and ~75 kB of packaging on top of the base image (`docker history`); the rest of the
1.31 GB is the shared GoW base.

Caveats: the base image was already pulled; network time for `docker pull` is excluded (it is
identical for both). `docker build --no-cache` still runs on a machine with a warm apt cache in the
base layer, but all Rust compilation starts from an empty cache mount. Builds ran with other spike
worktrees idle; a parallel `cargo build` on this 16-core host would inflate them.

## Caveats and what is not measured

1. **Software rendering only.** No GPU is exposed to containers. Both apps use llvmpipe/lavapipe;
   Rune additionally keeps its idle frames on `CpuPainter` when only a software Vulkan adapter is
   present. Its GPU path (`wgpu` + Vulkan + presentation) is **not measured here**. On a real GPU,
   expect different absolute memory (GPU targets, swapchains) but the same "one process, no WebKit"
   structure.
2. **The Rune app at this commit is a scaffold.** The Profiles screen renders placeholder text
   (`profiles`), not the card grid, cover images, dialogs or toasts the other agents are writing.
   Its ~143 MiB is a floor for the framework, not for the finished screen. **Re-run
   `scripts/measure.sh` after the screens land** — this document and the harness are built for that.
3. The Dioxus baseline is the real app against the seeded dev Wolf; its 435 MiB includes WebKit
   page caches, the DOM and the JS focus/sound layers, so it is a fair "current product" number.
4. First-frame timing is measured from the compositor side (first visibly non-black frame), not from
   a presentation timestamp. Rune's `ready_ms` (87 ms, process start → `on_ready`) says the
   framework itself is much faster than the 0.83 s "visible content" number; the gap is dominated by
   the entrypoint, Wayland round trips and the harness's screencopy resolution. Do not compare
   `ready_ms` with the Dioxus "visible content" number directly.
5. Rune leaves the Wayland `app_id` unset (sway reports `app_id: null`), while Dioxus reports
   `wolf-ui`. That is a real product gap for compositor window rules and is why the harness counts
   any `xdg_shell` toplevel instead of matching an app id. Reported as a known issue.
6. Idle CPU was sampled with `cgroup cpu.stat`, which includes everything in the container
   (including Docker's `exec` shells). The single-exec 60 s window keeps that noise at ~0.001 %.
7. No touch, gamepad or audited input timing is measured here; those belong to the input/focus work
   and Moonlight's Wayland touch path.

## Artifacts

Under `/tmp/wolf-rune-proof/measure/`:

- `measure-dioxus-baseline.md`, `measure-rune-scaffold.md` — generated tables for the runs above.
- `frames-dioxus-baseline/{first-frame,settled}.png` — 1280×720 screenshots of the live app.
- `frames-rune-scaffold/{first-frame,settled}.png` — the Rune placeholder screen.
- `raw-*/` — per-process TSV samples, app logs, aggregate output.
- `dioxus-build-{cold,warm}.log`, `rune-build-{cold,warm}.log`, `docker-images.txt` — build and
  image-size evidence.
