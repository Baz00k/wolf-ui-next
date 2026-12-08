# CPU painter: a turned plain box (`El::rotate` on a filled leaf) sends the first frame to the GPU

<!-- Filed as https://github.com/anomalyco/rune/issues/4540; fixed upstream in #4547 (`f22ab04ca`), picked up with the bump to `554c6fd6`. Review notes for us are at the bottom, below the line. -->

**Rev:** `35244aa0bb7c02251a071d966881741c55d17c58` (also unchanged at `40da3c0d`, the head of `dev` on 2026-12-09).
**Platform:** Linux, Wayland, `CpuFirst::Auto` (default), Mesa lavapipe as the only Vulkan device.
The compositor is a smithay-based one that only shows fullscreen toplevels and composites `wl_shm`
buffers in software (Games on Whales' Wolf). Nothing below depends on that compositor.

## Problem

A filled, rounded leaf element turned by `El::rotate` by anything other than a multiple of 90° is
drawn through a turned layer. `CpuPainter` cannot paint a turned layer
(`NeedsGpu::TurnedLayer`), so a single small turned box anywhere in the first view makes the
window skip its CPU-first frame and wait for the GPU. With lavapipe that wait is about 1.3 s of
pipeline builds, and the window has no buffer at all until then, so it is not on screen.

`El::rotate` already turns a leaf that paints only a vector `Shape` directly, without a layer
(`can_direct_rotate_shape`, added for #421). A leaf that paints only a box (fill, uniform or
per-corner radius, border) has the same property but still opens a layer.

Common case: icon glyphs built from rounded bars (arrow heads, a close "×", chevrons). In our app,
the back arrow and a logout arrow in the header were enough to delay the first visible frame from
about 10 ms to about 1.34 s after process start.

## Minimal repro

```rust
use rune::{App, AppSpec, Color, El, el};

fn view(_: &(), _: &mut rune::Cx<()>) -> El {
    let turn = std::env::var("REPRO_ROTATE").map_or(true, |v| v != "0");
    let bar = el().absolute(380.0, 280.0).size(200.0, 24.0).radius(12.0).fill(Color::WHITE);
    let bar = if turn { bar.rotate(0.7) } else { bar };
    el().w_full().h_full().fill(Color { r: 0.1, g: 0.1, b: 0.1, a: 1.0 }).child(bar)
}

fn main() {
    let start = std::time::Instant::now() - rune::process_age().unwrap_or_default();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        let mut marks = rune::marks::marks();
        marks.sort_by_key(|(_, at)| *at);
        for (name, at) in marks {
            eprintln!("{:8.1} ms  {name}", at.saturating_duration_since(start).as_secs_f64() * 1e3);
        }
    });
    App::new(AppSpec::new("turned box", (1920.0, 1080.0), || (), view)).full_screen(true).run();
}
```

Run it on a Linux machine whose only Vulkan driver is lavapipe, once with `REPRO_ROTATE=1` and
once with `REPRO_ROTATE=0`.

## Expected

Both runs present their first frame from `CpuPainter` within a few milliseconds of
`window.created` (`frame.first.cpu`), as the upright run does.

## Actual

Debug build of the program above, lavapipe (LLVM 20.1.2), 1920x1080, three runs each. Times are
Rune's launch marks in ms since process start; "on screen" is when the compositor first composited
a lit pixel, in ms after the process was launched (includes container start).

| `REPRO_ROTATE` | `window.created` | `cpu_first.needs_gpu` | `frame.first.presented` | on screen (median) |
| --- | ---: | ---: | ---: | ---: |
| `1` (turned 0.7 rad) | 15.3, 17.2, 15.5 | 19.2, 21.4, 19.2 | **1461.5, 1558.0, 1501.0** | 1802 ms (1696, 1802, 1907) |
| `0` (upright) | 16.8, 50.1, 16.5 | not reached | **24.1, 60.5, 24.9** | 311 ms (261, 311, 793) |

With the turned bar, the marks show `frame.first.masks` → `cpu_first.needs_gpu` →
`gpu.window.start`, and nothing reaches the display until `gpu.window.handed`. With
`RUNE_GPU_LOG=1` the upright run logs "the GPU is a software one: the window stays on the CPU
renderer" and the turned run logs "the window is the GPU's from here".

## Where

- `crates/rune/src/runtime/paint/build.rs:563-590`: any `own_turn` that
  `can_direct_rotate_shape` rejects calls `open_turned_layer`.
- `crates/rune/src/runtime/paint/helpers.rs:532` (`can_direct_rotate_shape`): returns `false`
  unless the node has a `Shape` (`if !n.vis.has_shape() … return false` at line 543), and
  requires `v.fill.a == 0.0` (line 570) and no border, so a box never qualifies.
- `crates/rune/src/render/cpu_boot.rs:283`: `Some(Kind::Layer) if i.border[1] != 0.0 &&
  bin::quarter(i).is_none() => Some(NeedsGpu::TurnedLayer)`.
- `crates/rune/src/window/linux/cpu_frame.rs:406-437`: on a `NeedsGpu` error that isn't
  degradable-after-GPU-failure, the frame aborts and `start_gpu_for_needs_gpu` runs. On the first
  frame there is no previous buffer to keep, so the window stays unmapped.
  (`window/win32/handover.rs:166-178`, `needs_gpu_frame_action`, does the same on Windows:
  `!first_frame_ready` → `WaitForGpu`.)

## Suggested fix

Extend the direct-turn path to leaf boxes: when a turned node has no children, no text, no image,
no mask, no blur and no cache, emit its fill and border as a turned rounded rectangle instead of
opening a layer. The `Shape` direct-turn path already turns geometry about the pivot, so the
simplest version converts the box to `Shape::rounded_rect_corners` (plus a stroked outline for the
border) and reuses it. That keeps the CPU first frame for icon glyphs and also saves the GPU an
offscreen target per turned bar.

A more general fix is teaching `CpuPainter` to composite a turned layer (resample the layer's
target through the inverse turn, as the GPU path does), which would also cover turned subtrees with
text. That is bigger; the leaf-box case alone covers icon glyphs.

Workaround we use: draw each turned bar as `Shape::new().line(a, b, width, LineCap::Round, color)`
in an unturned leaf.

## Related

- #421 (closed): rotation without an offscreen layer, for `Shape` leaves.
- #1233 (closed): quarter-turn layers in the browser CPU renderer.
- #2068 (closed): stay on `CpuPainter` when the adapter is a software one. This issue is the case
  where that policy is bypassed by the first frame.
- #4415 (open): general 2D affine subtree transforms; would make the general fix more important.

---

Review notes (not part of the issue):

- Duplicate search, `gh issue list -R anomalyco/rune --state all --search …` with: `TurnedLayer`,
  `cpu_first rotate`, `CPU-first first frame GPU`, `needs_gpu first frame`, `rotate CPU painter`,
  `El::rotate CPU`, `turned layer CPU`, `rotate needs GPU`, `rotate leaf box layer`,
  `rotate without offscreen layer`, `direct rotate rect`, `first frame waits for GPU`,
  `window invisible until GPU`, `lavapipe startup`, `software GPU first frame`,
  `cpu first Linux blank`, `NeedsGpu degradable first frame`. No duplicate; related ones listed above.
- Newer revisions: 4 commits after our pin (`865c50b0`, `7f51fc9c`, `22c732ed`, `40da3c0d`); none
  touch this path.
- Repro: `crates/wolf-ui-rune/examples/turned_box.rs`; numbers from running it under Wolf's
  compositor with `scripts/measure-wolf.sh` (see docs/measurements.md, "Launch → first frame").
