# Measurements — Rune spike vs the Dioxus + WebKitGTK app (issue #45)

Evidence for the spike's "same measurements as the baseline above" checks. **The primary numbers
below are measured under Wolf's own compositor**, not a stand-in desktop: Wolf UI only ever runs
inside the virtual Wayland compositor Wolf hands to a Moonlight session
(`gst-plugin-wayland-display`'s `waylanddisplaysrc`, a smithay compositor).

The previous sway-headless harness is kept as a secondary comparison (a real GPU compositor with
server-side decorations, closer to a desktop than to Wolf).

Raw output, screenshots, logs and build logs: `/tmp/wolf-rune-proof/measure-wolf/`.

> **Read the caveats before quoting these numbers.** This host exposes no GPU to containers, so the
> compositor runs its software render target and both apps use llvmpipe/lavapipe. The Rune app at
> this commit still renders placeholder screens. The ratios are useful; the absolute numbers are
> not production numbers.

## What is measured

| metric | how |
| --- | --- |
| All app processes | `docker exec` scans `/proc/<pid>/smaps_rollup` (`Pss:`/`Rss:`) and `/proc/<pid>/status` (`Threads:`) inside the app container. Summed per process. |
| App idle CPU | Whole-container cgroup v2 `/sys/fs/cgroup/cpu.stat` `usage_usec` delta over exactly one 60 s window, read by a single `docker exec … sleep 60`. |
| Wolf compositor CPU | Same cgroup method in the compositor sidecar, over the **same wall-clock window** (both sleeps run concurrently). |
| Frames the compositor produced | The sidecar's appsink counts every buffer; the stats file is read at both ends of the window. Caps are 1920×1080@60, so this is also the encoder's frame rate. |
| Launch → first visible content | The sidecar samples the composited output every frame (every 16th byte of R/G/B, >5% grey) after a 7 s warm-up; the first frame after the app container starts with any lit sample is the content frame. |
| Launch → first client buffer | `WAYLAND_DEBUG=1` in a separate short phase: time from the app's first Wayland protocol line to its first `wl_surface.attach(wl_buffer)`, both stamps from the same clock. |
| app_id / fullscreen | Parsed from that same `WAYLAND_DEBUG` log: `xdg_toplevel.set_app_id`, `set_fullscreen`/`set_maximized`/`set_tiled`, `xdg_toplevel.configure(w, h, states)`, and the `wl_shm` `create_buffer` geometry. |
| Client frame proof | After the ids phase the harness copies the largest `memfd` from the compositor's `/proc/1/fd` (the app's `wl_shm` pool) and converts the attached buffer to PNG. This is the exact buffer the app handed Wolf, independent of what the software renderer does with it. |
| Image size / binary | `docker image inspect .Size`; `stat` of `/opt/wolf-ui/wolf-ui` in the image. |

## The harness uses Wolf's real compositor

`crates/wolf-ui-rune/scripts/measure-wolf.sh` starts a sidecar container **from the running dev
Wolf container's exact image** and runs the same pipeline Wolf builds in
`start_video_producer` (`src/moonlight-server/streaming/streaming.cpp`):

```
waylanddisplaysrc name=wolf_wayland_source render-node=software !
  video/x-raw,width=1920,height=1080,framerate=60/1 !
  queue ! appsink sync=true max-buffers=1
```

Wolf uses `interpipesink sync=true async=false max-buffers=1` here; the appsink replaces only the
sink so the sidecar can count frames, time the first one and keep proof frames. The element, plugin
binary, caps, socket naming (`ListeningSocketSource::new_auto()` → `wayland-N` in
`XDG_RUNTIME_DIR`) and output (1920×1080@60) are Wolf's.

- The app container gets **only** the Wayland socket, exactly like a Wolf app container:
  `XDG_RUNTIME_DIR=/tmp/sockets` (Wolf's own path, bind-mounted at the same path), `WAYLAND_DISPLAY`
  discovered from the socket the element created, and the dev Wolf API socket at
  `/tmp/sockets/wolf.sock`. It runs the image's normal GoW entrypoint.
- The compositor is **not** in the measured container; its memory/CPU is reported separately, like
  Wolf's compositor process is separate from the app container.
- `render-node=software` is used because no `/dev/dri` is exposed to containers here. The element
  selects its EGL software device (`EGL_MESA_device_software`, llvmpipe) and advertises only
  `wl_shm` + `wl_shm` formats 0 (ARGB8888) and 1 (XRGB8888); there is no dmabuf path.
- The sidecar image adds `python3-gi` + GStreamer typelibs to the Wolf image
  (`measure-wolf-compositor.Dockerfile`); nothing about the compositor is substituted.
- Before the app launches the harness waits 7 s for the software output buffer to settle to fully
  black. Before that it contains a few uninitialized lit samples; the first content timestamp is
  therefore always the app's, never compositor startup noise.

## Environment

| | |
| --- | --- |
| CPU | AMD Ryzen 9 9955HX, 16 cores visible to this VM (`nproc` = 16) |
| RAM | 48 GiB |
| Kernel | 7.0.14-32-pve (Proxmox VM) |
| GPU | NVIDIA (10DE:2D30) + AMD (1002:13C0) on the host, **not exposed to containers**; no `/dev/dri` in either container |
| Rendering | software: Mesa llvmpipe (GL) / lavapipe (Vulkan) |
| Docker | 29.10.1, BuildKit, runc (cgroup v2) |
| Base image | `ghcr.io/games-on-whales/base-app:edge` (Ubuntu 25.04, 1183 MiB), already local |
| Wolf image | `ghcr.io/games-on-whales/wolf:stable@sha256:28b525d0d596…` — the image of the running `wolf-ui-next-dev-wolf-1` |
| Wolf API | dev Wolf from `dev/compose.yml`; `/tmp/sockets/wolf.sock` available to both apps |

## Reproduce

```sh
# 1. Compositor sidecar: Wolf's exact running image + python3-gi. Context = repo root.
docker build \
  --build-arg WOLF_IMAGE=$(docker inspect -f '{{.Config.Image}}' wolf-ui-next-dev-wolf-1) \
  -f crates/wolf-ui-rune/scripts/measure-wolf-compositor.Dockerfile \
  -t wolf-ui-measure-wolf-compositor:dev .

# 2. Images. Context = repo root for both.
docker build -t wolf-ui-next:dev .                                   # Dioxus baseline
docker build -f crates/wolf-ui-rune/Dockerfile -t wolf-ui-rune:dev . # Rune (Wolf-only features)

# 3. Measure under Wolf's compositor. Two phases per run: ids/proof (WAYLAND_DEBUG,
#    client buffer, app_id/fullscreen) then meter (clean 60 s idle sample).
crates/wolf-ui-rune/scripts/measure-wolf.sh wolf-ui-next:dev dioxus-baseline
crates/wolf-ui-rune/scripts/measure-wolf.sh wolf-ui-rune:dev rune-scaffold

# Optional: MEASURE_SECONDS / MEASURE_SETTLE / MEASURE_ID_SETTLE / MEASURE_OUT /
# MEASURE_COMPOSITOR_WARMUP / MEASURE_CONTENT_WAIT / MEASURE_WIDTH/HEIGHT/FPS /
# MEASURE_RENDER_NODE / MEASURE_WOLF_CONTAINER / MEASURE_REBUILD_COMPOSITOR.

# Secondary: the old sway-headless harness (wlroots + pixman, server-side decorations).
crates/wolf-ui-rune/scripts/measure.sh wolf-ui-next:dev dioxus-sway
crates/wolf-ui-rune/scripts/measure.sh wolf-ui-rune:dev rune-sway
```

## Results under Wolf's compositor (60 s idle after settle, 1920×1080@60)

Same host, same compositor, same Wolf API socket. Software rendering for the compositor and both
apps (no GPU exposed). Ranges are three runs each.

| metric | Dioxus + WebKitGTK (`wolf-ui-next:dev`) | Rune (`wolf-ui-rune:dev`) | Rune vs baseline |
| --- | ---: | ---: | ---: |
| image size | 1458 MiB (1529.3 MB) | 1237 MiB (1296.8 MB) | **−221 MiB** |
| release binary | 16.9 MiB | 36.9 MiB | +20 MiB |
| processes in app container | 3 | 1 | |
| total PSS, all processes | **485.5 MiB** (485.0–486.8) | **170.4 MiB** (169.4–170.4) | **−65 %** |
| total RSS (shared pages double-counted) | 662.5 MiB | 171.7 MiB | −74 % |
| threads | 132 (132–133) | 49 | −63 % |
| app idle CPU, 60 s | 0.79 s = **1.32 %** of one core (1.10–1.32) | 0.035 s = **0.06 %** of one core | **≈ −95 %** |
| Wolf compositor CPU while app idle, 60 s | 105.0 s = **174.9 %** of one core (165–175) | 57.8 s = **96.2 %** of one core (94–96) | **−45 %** |
| compositor CPU per produced frame | 29.1 ms (27.5–29.1) | 16.0 ms (15.7–16.0) | −45 % |
| frames produced in the 60 s window | 3604 (60.00 fps) | 3604 (60.01 fps) | same |
| launch → first visible content | **0.72 s** (0.34–0.72) | **n/a** — client buffer never reaches the software output, see below | |
| connect → first `wl_surface.attach(wl_buffer)` | 0.09 s | 0.01 s | |
| app_id | `wolf-ui` | `wolf-ui` | same |
| window at compositor output size | yes, 1920×1080 fullscreen configure; app calls `set_fullscreen` | 1920×1080 fullscreen configure, but the app never requests fullscreen | product gap |
| compositor sidecar PSS / threads (excluded from app totals) | 224.2 MiB / 40 | 204.6 MiB / 39 | |

The compositor produces frames **continuously at 60 fps** because the pipeline pulls like Wolf's
`interpipesink sync=true` + encoder; this is the load Wolf's encoder sees while a launcher is on
screen, not a "redraw only on damage" number. A static launcher and an animating one both cost
~60 frames/s; the difference is how much the compositor has to redraw, which is why Dioxus's
animated WebKit content costs ~1.8× the compositor CPU of Rune's static (black) output here.

### Per-process breakdown (end of the 60 s window)

Dioxus + WebKitGTK:

| process | PID | PSS MiB | RSS MiB | threads | CPU % of one core |
| --- | ---: | ---: | ---: | ---: | ---: |
| `wolf-ui` (GTK app + tao/wry) | 1 | 133.3 | 210.6 | 64 | 0.032 |
| `WebKitWebProces` (renderer) | 136 | 313.3 | 386.0 | 57 | 1.220 |
| `WebKitNetworkPr` (network) | 134 | 38.8 | 65.9 | 11 | 0.000 |
| **total** | | **485.5** | **662.5** | **132** | **≈1.25** |

Rune:

| process | PID | PSS MiB | RSS MiB | threads | CPU % of one core |
| --- | ---: | ---: | ---: | ---: | ---: |
| `wolf-ui` (single process) | 1 | 170.4 | 171.7 | 49 | 0.048 |
| **total** | | **170.4** | **171.7** | **49** | **≈0.05** |

## Rune's output is black under the software compositor — root cause: it never requests fullscreen

This is a real finding, not a harness artifact, and it has a one-line fix on the Rune side.

- Dioxus/WebKit calls `xdg_toplevel.set_fullscreen`; its compositor output matches its submitted
  `wl_shm` buffer pixel-for-pixel (both are 13.28 % lit in `proof-dioxus-*`).
- Rune sends `xdg_toplevel.set_app_id("wolf-ui")`, a 1920×1080 configure ack, an opaque region and
  a 1920×1080 ARGB8888 buffer with a **full opaque alpha channel** — but no `set_fullscreen`. Its
  submitted buffer has content (`proof-rune-wolf-submitted-buffer.png`, 0.014 % lit: the placeholder
  text), while every composited frame is exactly black (`proof-rune-wolf-compositor-black.png`,
  0 % lit). The app's buffer is present in the compositor's fd table as `/memfd:rune-frame`, so it
  really did render inside the Wolf session.
- `scripts/measure-wolf-probe-shm.c` isolates the variable with a 75-line wl_shm/xdg-shell client
  that paints a white quadrant on grey. Under the same `waylanddisplaysrc`:

  | probe variant | compositor output |
  | --- | ---: |
  | ARGB8888 + `damage`, fullscreen | 100 % lit |
  | ARGB8888 + `damage_buffer`, fullscreen | 100 % lit |
  | XRGB8888 + `damage`, fullscreen | 100 % lit |
  | XRGB8888 + `damage_buffer`, fullscreen | 100 % lit |
  | ARGB8888, no opaque region, fullscreen | 100 % lit |
  | **ARGB8888, min-size like Rune, no fullscreen** | **0 % lit** |
  | ARGB8888, no fullscreen | 0 % lit |
  | ARGB8888, no opaque region, no fullscreen | 0 % lit |

  Buffer format, `damage` vs `damage_buffer`, opaque region and the 420×400 minimum size are all
  irrelevant. Only the fullscreen request makes Wolf's compositor map/render the surface on a
  single-buffer-commit client. Raw results: `probe/results.txt`.

**Recommendation:** make the Rune window fullscreen (it is a 10-foot launcher that always fills
Wolf's output). That should also be the product behaviour. Until that lands, any Rune number in the
table above is for a process whose output Wolf's compositor does not show; the memory, thread and
app-idle-CPU numbers are still valid, and the client-buffer capture proves it rendered.

## Secondary: sway headless (wlroots, server-side decorations)

This section is the original harness. It is **not** Wolf's compositor: sway advertises
`zxdg_decoration_manager_v1`, so Rune gets an XRGB8888 buffer and renders, and sway's fullscreen
rule forces every window fullscreen. It is useful as "a real GPU-style compositor" comparison and as
a proof that the Rune binary itself draws.

| metric | Dioxus + WebKitGTK | Rune | Rune vs baseline |
| --- | ---: | ---: | ---: |
| image size | 1458 MiB | 1237 MiB | −221 MiB |
| processes in container | 3 | 1 | |
| total PSS | 449.9 MiB | 156.2 MiB | −65 % |
| total RSS | 624.1 MiB | 161.9 MiB | −74 % |
| threads | 138 | 50 | −64 % |
| idle CPU, 60 s | 1.444 s = 2.40 % | 0.038 s = 0.06 % | −97 % |
| launch → first mapped window | 0.68 s | 0.61 s | |
| launch → first visible content | 0.84 s | 0.95 s | |
| Rune `ready_ms` (process start → `on_ready`) | — | 6 ms | |

The app-idle CPU here is higher than the Wolf run for Dioxus (2.40 % vs 1.32 %) because sway's
screencopy/`grim` probing and the WebKit animation phase differ; treat the two compositors as
separate comparisons, not one series.

### Probe build (for the fullscreen finding)

```sh
cd crates/wolf-ui-rune/scripts
wayland-scanner client-header /usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml \
  xdg-shell-client-protocol.h
wayland-scanner private-code  /usr/share/wayland-protocols/stable/xdg-shell/xdg-shell.xml \
  xdg-shell-protocol.c
gcc -O2 measure-wolf-probe-shm.c xdg-shell-protocol.c -o probe-shm \
  $(pkg-config --cflags --libs wayland-client)
# then run it as an app container against a running measure-wolf compositor:
#   docker run --rm --entrypoint /probe -e XDG_RUNTIME_DIR=/tmp/sockets \
#     -e WAYLAND_DISPLAY=wayland-N -v /tmp/sockets:/tmp/sockets \
#     -v "$PWD/probe-shm:/probe:ro" wolf-ui-measure-wolf-compositor:dev argb damage
```

## Caveats and what is not measured

1. **Software rendering only.** Neither app nor compositor gets a GPU. `waylanddisplaysrc
   render-node=software` composites every 1920×1080 frame on the CPU with llvmpipe; the
   ~1.0–1.75 cores of compositor CPU is a software-compositor number. On a real Wolf host this is
   GPU/encoder work and should be much cheaper. Rune's wgpu/Vulkan path (`dmabuf` presentation) is
   **not** exercised at all here; the compositor advertises no dmabuf and only `wl_shm`.
2. **The compositor sidecar is measured with an appsink**, not Wolf's `interpipesink` + encoder.
   The Python callback + per-frame lit sampling add a little CPU to the compositor total. Compare
   Dioxus vs Rune, do not read 175 % as Wolf's production encoder cost. Wolf's encoder itself
   (x264/vaapi/nvenc) is not measured.
3. **Frames are pull-driven and constant.** The source renders whenever the sink asks, so both apps
   produce 60 fps whether or not they commit. "Frames produced" is therefore identical by
   construction; the meaningful difference is compositor CPU per frame.
4. **Rune at this commit is a scaffold** that renders placeholder text, not the finished card grid,
   covers, dialogs and toasts. Its 170 MiB / 49 threads are a floor for the framework; re-run
   `measure-wolf.sh` after the screens land.
5. **Rune's compositor output is black** because the app never requests fullscreen (see the probe
   table). Its submitted buffer and memory/CPU are still valid; its "first visible content in the
   compositor" is not measurable until the fullscreen fix lands. The sway section shows the binary
   does draw when a compositor maps it.
6. The Dioxus baseline is the real app against seeded dev Wolf; its memory includes WebKit page
   caches, DOM and JS layers. Its 1458 MiB image is unchanged by this work.
7. `WAYLAND_DEBUG` (ids phase) inflates app logs; that phase is used only for protocol facts and
   proof, never for CPU numbers. The meter phase runs without it.
8. First-content timing is a per-frame scan of the composited output, not a presentation timestamp;
   resolution is one frame (16.7 ms) plus the app's own paint.
9. Input, touch, gamepad and audio timing are not measured here; they belong to the input/focus work
   and Moonlight's Wayland touch path.

## Artifacts

Under `/tmp/wolf-rune-proof/measure-wolf/`:

- `proof-dioxus-wolf-compositor.png`, `proof-rune-wolf-compositor-black.png` — the compositor's
  settled 1920×1080 output for both apps.
- `proof-dioxus-wolf-submitted-buffer.png`, `proof-rune-wolf-submitted-buffer.png` — the exact
  `wl_shm` buffer each app attached inside the Wolf session, converted from the compositor's memfd.
- `measure-wolf-dioxus-baseline-{ids,meter}.md`, `measure-wolf-rune-scaffold-{ids,meter}.md` —
  generated tables; `run-*.log` — full harness output.
- `frames-*`, `raw-*`, `logs-*` — per-run captured frames, per-process TSV samples, app and
  compositor logs (WAYLAND_DEBUG in the ids phases).
- `probe/` — `probe-shm.c`, built binary, `results.txt` (fullscreen matrix).
- `sway/` — secondary harness output and tables.
- `rune-build.log`, `wolf-compositor-build.log` — image builds.

## Full app under Wolf's compositor (2026-12-08, `chore/rune-rewrite-spike`)

Same harness (`scripts/measure-wolf.sh`), `waylanddisplaysrc` 1920x1080@60 `render-node=software`,
live dev Wolf API, 60 s idle on the profiles screen. Rune = integrated app (all screens, dialogs,
gamepad, audio) with the Wolf-only feature set, fullscreen requested at runtime and sized from
`GAMESCOPE_WIDTH/HEIGHT`. Artifacts: `/tmp/wolf-rune-proof/final/`.

| metric | Dioxus + WebKitGTK | Rune |
| --- | ---: | ---: |
| image size | 1458 MiB | 1237 MiB |
| release binary (stripped) | 16.9 MiB | 37.6 MiB |
| processes / threads | 3 / 133 | 1 / 46 |
| total PSS | 487.6 MiB | 199.1 MiB |
| total RSS | 667.3 MiB | 204.3 MiB |
| app idle CPU (60 s) | 0.790 s (1.32 %) | 0.029 s (0.05 %) |
| Wolf compositor CPU while app idles | 166 % of a core | 170 % of a core |
| launch → first visible content | 0.67 s | 1.56–1.93 s |
| warm image rebuild after an app change | ~25 s | ~11 s |

Notes: the compositor produces 60 fps regardless of the client (software path), so its CPU is
the same for both apps once both are visible. The launch row above is superseded by the next
section: the diagnosis given here at first (fullscreen only requested from `on_ready`) was wrong.

## Launch → first frame (2026-12-08, startup work)

Same harness and compositor. Artifacts: `/tmp/wolf-rune-proof/startup/`.

### What the time was spent on

Timeline from `WOLF_UI_STARTUP_TRACE=5` (Rune's launch marks + ours, ms since process start) and
`WAYLAND_DEBUG=1`, one run each (`before-trace/`, `after-trace/`, `glyphs-trace/`):

| step | before (`ccdbf04`) | after |
| --- | ---: | ---: |
| `main` | 0.2 | 0.2–0.3 |
| winit loop running, fonts loaded, `AppSpec::setup` done | 2.4–3.7 | 2.6–3.4 |
| Wayland toplevel created, `set_fullscreen` + first commit (`window.native`) | 6.0–6.8 | 6.1–12.1 |
| first view laid out (`frame.first.layout`) | 9.2–9.8 | 8.5–19.4 |
| CPU painter: `cpu_first.needs_gpu` → frame dropped, GPU started | **9.3–10.0** | not reached |
| CPU frame painted and attached (`frame.first.presented`) | — | **9.4–23.3** |
| `on_ready` (services, Wolf API) | 1006 (Rune's 1 s fallback) | 9.4–23.4 |
| profiles loaded from Wolf | 1010 | 11–34 |
| lavapipe adapter / device | 26–30 / 53–60 | 39–84 / 72–125 |
| GPU pipelines built, window handed to the GPU, first frame | **1316–1342** | not needed: lavapipe is software, window stays on the CPU painter (`gpu.window.software_deferred` at ~300–380) |
| app connect → first `wl_surface.attach` (WAYLAND_DEBUG) | 1.34 s | 0.01 s |
| `set_fullscreen` requests | 2 (creation + `on_ready`) | 1 (creation) |

Process start → first frame is now ~9 ms on a quiet host (23 ms with other agents' builds
running). The remainder of launch is the GoW entrypoint (`/entrypoint.sh` cont-init scripts →
`startup-app.sh`, ~100–180 ms, the same base image and scripts as the Dioxus image) and ~50 ms of
software compositing before the frame is in the output.

### Root cause and fixes

1. **The first frame needed the GPU.** Rune opens Linux windows on its CPU painter and paints the
   first frame in a few ms, but that painter can't draw a *turned layer*. `El::rotate` on a
   filled bar (the logout arrow head and the back chevron in the header, the dialog close ×) is
   drawn as a turned layer, so Rune dropped the CPU frame and waited ~1.3 s for lavapipe to build
   its pipelines; the window had no buffer and was not on screen. Fixed by drawing those bars as
   round-capped `Shape` lines (`src/ui/glyph.rs`); same geometry, see
   `/tmp/wolf-rune-proof/startup/glyphs/glyph-compare.png` (before/after crops at 2x). Now
   nothing on the first screen needs the GPU, and on software-only hosts the app stays on the CPU
   painter. **Rule for screens: don't `rotate` a non-`Shape` element.** On the first screen it
   hides the window until the GPU is ready; later it makes Rune hand over to the GPU, which on a
   software-only host keeps the previous frame on screen until lavapipe has built its pipelines
   (~1.3 s, once). `ui::spinner` still rotates a subtree (not on the first screen; not changed
   here, other agents own the screens).
2. **`App::full_screen(true)` works on Wayland.** winit sends `xdg_toplevel.set_fullscreen`
   before the first commit, and Wolf's compositor shows that first buffer. The extra
   `tx.set_full_screen(true)` from `on_ready` (added on the wrong assumption that Rune ignores it
   on Linux) only cost a second configure and a full repaint, so it is gone.

### Launch → first visible frame, before / after / Dioxus

`scripts/startup-summary.py`: five interleaved rounds (before, after, Dioxus), meter phase only (no
`WAYLAND_DEBUG`). Raw: `/tmp/wolf-rune-proof/startup/runs/`, table
`/tmp/wolf-rune-proof/startup/matrix-summary.md`. `docker run` → container started varied from 40 ms
to 3.4 s during these runs (other agents were using the Docker daemon), so medians are also given
from container start (`docker inspect .State.StartedAt`), which removes that noise.

"First lit" is the harness' old metric (any pixel > 5 % grey). It counts Dioxus's **blank
off-white GTK window** (lit fraction 1.0) shown before WebKit paints, so it is not UI. "First UI"
is the first lit-fraction change with 0.01 % < lit < 50 % (both UIs are dark), which skips that
flash; for Rune the two are the same frame. Frames: `first-frames-r1.png` (Dioxus flash, Dioxus
UI, Rune first frame, Rune 22 ms later with profiles).

| median of 5 (ms) | Rune before | **Rune after** | Dioxus |
| --- | ---: | ---: | ---: |
| `docker run` → first lit frame | 1804 | **399** | 615 (the blank window, in all 5 runs) |
| `docker run` → first UI frame | 1804 | **399** | 1269 |
| container start → first UI frame | 1553 | **186** | 951 |

Raw values, container start → first UI frame: before 1458, 1543, 1553, 1696, 1699; after 158, 166,
186, 221, 236; Dioxus 772, 824, 951, 1071, 1135.

### Did not help / not needed

- The redundant `on_ready` fullscreen request: removing it did not change visibility
  (`nofs-trace/`); it saves one configure and one full repaint, not measurable time.
- Deferring fonts, setup or services: all of `main` → first layout is < 10 ms; nothing to gain.
- The first frame is the profile skeleton; profiles arrive from the Wolf API 2–10 ms after it and
  show one compositor frame later (~20 ms). Starting the API before the first frame would only
  race that.

### Upstream

Filed as anomalyco/rune#4540 and #4541 and fixed upstream the same day (#4547, #4544); the spike
now pins Rune `dev` `554c6fd6`, which includes both. Original drafts in `docs/upstream-issues/`: `cpu-painter-turned-leaf-box.md` (a turned plain box
makes the first frame wait for the GPU; repro `examples/turned_box.rs`: first frame at 1.46–1.56 s
turned vs 24–60 ms upright under this compositor) and `cpu-first-needs-gpu-reason.md` (launch
marks don't say which `NeedsGpu` reason caused the wait). Rune `dev` 4 commits past our pin
(`40da3c0d`) changes neither path.

## Final build, software vs GPU render node (2026-12-08)

Rune `rune-spike-f9a245c` (the published CI image: all polish merged, Rune `554c6fd6`) against
Dioxus `wolf-ui-next:dev`, each under Wolf's own `waylanddisplaysrc` at 1920×1080@60 against the
live dev Wolf API, settled on the loaded profiles screen, 60 s idle sample, one run per cell.
`software` is lavapipe/llvmpipe as before; `GPU` passes `/dev/dri` (AMD Raphael iGPU, RADV,
`renderD129`) to both containers and sets the compositor's `render-node`, as Wolf does for a GPU
session (`MEASURE_RENDER_NODE`, `scripts/measure-wolf.sh`).

| | Dioxus software | **Rune software** | Dioxus GPU | **Rune GPU** |
| --- | ---: | ---: | ---: | ---: |
| total PSS, all app processes | 468.8 MiB | **166.8 MiB** | 393.6 MiB | **102.2 MiB** |
| app processes / threads | 3 / 134 | **1 / 50** | 3 / 106 | **1 / 16** |
| app idle CPU, 60 s | 1.16 % of a core | **0.05 %** | 1.29 % | **0.04 %** |
| Wolf compositor CPU while the app idles | 172 % | 182 % | 35 % | 34 % |
| launch → first visible content | 1.59 s | **0.25 s** | 0.32 s | **0.27 s** |
| connect → first `wl_surface.attach` | 0.09 s | 0.01 s | 0.07 s | 0.01 s |

- Rune keeps its startup and idle advantage with or without a GPU: ~⅓–¼ of Dioxus's memory and
  ~1/25 of its idle CPU. On the GPU its PSS drops another 65 MiB (no lavapipe working set).
- Dioxus's first content gains the most from the GPU (1.59 → 0.32 s): WebKit's own compositing is
  the slow part on software.
- The compositor's cost is Wolf's, not the app's: 60 fps encode-side compositing costs ~1.7–1.8
  cores on software and ~⅓ core on the iGPU regardless of which app idles under it.
- Dev Wolf caveat: after the host reboot Wolf served `/api/v1/profiles` bodies over 64 KiB
  NUL-padded past byte 65,494 (both apps showed "Profiles unavailable"). The dev seed's Stress
  profile was trimmed from 20 to 15 apps (63 KB) for these runs; see the report.

## Image cache (2026-12-09)

Persistent icon/cover cache (`src/image_cache.rs`; README "Image cache"). Artifacts:
`/tmp/wolf-rune-proof/image-cache/` (`runs2/` is the table below, `rounds.sh` and `summary.py`
reproduce it).

### Where the time went before

Fetch, through the dev Wolf socket (`curl --unix-socket … /api/v1/utils/get-icon`, 5 runs):

| icon | bytes | fetch |
| --- | ---: | ---: |
| `icons/orange.png` (local file in Wolf's state folder) | 546 | 0.4–1.4 ms |
| `https://raw.githubusercontent.com/…/test_ball_icon.png` | 9,821 | **66–290 ms** |

Wolf's `get-icon` (`state/utils.cpp` `get_icon`) re-downloads every `http(s)` icon with curl on
every request and sends no `ETag`, `Last-Modified` or `Cache-Control`. Wolf's own docs and the GoW
default config use URLs for covers, so every Wolf UI open pays one internet download per cover.

Decode + downscale + mips (release build, Rune's `ImageCache::load_scaled`, median of 6, off the
UI thread on Rune's decoder threads, in parallel across covers):

| source | bytes | 267 px target | 534 px target (2× scale) |
| --- | ---: | ---: | ---: |
| dev seed icon | 546 | 0.35 ms | 0.35 ms |
| 600×800 test ball | 9,821 | 2.3 ms | 6.1 ms |
| 600×900 cover, 256 colours | 411,704 | 4.8 ms | 6.6 ms |
| 600×900 cover, full colour | 2,537,496 | 9.3 ms | 10.8 ms |
| 1200×1800 cover | 9,983,310 | 30.5 ms | 32.1 ms |

Reading back a 200×267 RGBA buffer from disk costs ~0.03 ms. Caching decoded pixels would save at
most ~10 ms per typical cover, all of it already off the UI thread, while storing 190–1,140 KB per
cover per display scale. **The cache stores the source bytes.** They are the slow part, don't
depend on the session's resolution, and are what revalidation compares.

### Where it persists

Wolf's docker runner bind-mounts `HOST_APPS_STATE_FOLDER/<paired client>/<app title>` at the
fixed path `/home/retro` in every app container (`sessions/common.cpp`, created by
`state/sessions.hpp` `create_stream_session`). No admin setup is needed, and it survives the
container (`WOLF_STOP_CONTAINER_ON_EXIT` removes the container, not the folder). This image runs
as root (`UNAME=root`), and the GoW entrypoint's `gosu root` sets `HOME=/root`, which is *not*
that mount. So the cache defaults to `/home/retro/.cache/wolf-ui/images`, with `XDG_CACHE_HOME`
and `WOLF_UI_CACHE_DIR` overrides and `WOLF_UI_IMAGE_CACHE=false` to turn it off.

### Cold vs warm open, Wolf's compositor, GPU render node

`scripts/measure-wolf.sh` (`MEASURE_RENDER_NODE=/dev/dri/renderD129`, AMD Raphael iGPU, live dev
Wolf API). The app starts with `WOLF_UI_STARTUP_TRACE=5 WOLF_UI_STARTUP_TRACE_PROFILE=alice`, which
opens Alice's apps grid as soon as services start (the harness has no input). New mark:
`images.apps_grid_settled`, the first moment the grid has drawn every image it asked for. Alice's
grid has one local cover (Steam, `icons/blue.png`) and one remote cover (Broken Pull, the GitHub
test ball). `MEASURE_APP_HOME` bind-mounts a host dir at `/home/retro`, as Wolf does: a fresh
empty dir for **cold**, the same dir every round for **warm**; **off** is
`WOLF_UI_IMAGE_CACHE=false` (the code path before this change). Seven interleaved rounds.

| config | process start → apps grid fully loaded | apps list loaded → all covers drawn |
| --- | ---: | ---: |
| off (no cache, the previous behaviour) | 103.7 ms (97.0–131.1) | 82.2 ms (73.2–97.0) |
| cold (empty cache) | 110.8 ms (106.9–272.1) | 87.9 ms (86.0–217.0) |
| **warm (cache present)** | **43.1 ms (40.8–133.1)** | **20.5 ms (14.6–42.3)** |

Medians (range). Round 5 stalled both cold and warm (host load from other builds; first frame
55/91 ms instead of ~20). A cold open costs the same as no cache (the extra disk miss is ~0.1 ms
on the blocking pool); a warm open draws the grid ~60 ms sooner here. That is the GitHub download
Wolf repeats on every open: it scales with every remote cover and with the uplink, and a warm
grid no longer depends on Wolf's internet access at all. What remains in the warm 20 ms is
the disk read, decode and the UI thread being free (it is busy with Rune's GPU device setup at
the same time). The cold and warm final frames are pixel-identical (`compare -metric AE` = 0;
`cold-apps-grid.png`, `warm-apps-grid.png`).

Every warm open still makes one background `get-icon` per cached path (the revalidation), after
the grid is drawn; an unchanged answer does nothing else (no decode, no write, no commit). Idle
work is unchanged: nothing polls, and the two blocking-pool threads exit after 10 s.

End-to-end corrupt file: truncating the ball's cache file to 5,000 bytes gave `WARN dropping
corrupt image cache entry`, a normal fetch (grid at 299.5 ms, a slow GitHub download), and a
rewritten 9,965-byte entry. The next open was warm again (39.7 ms).
