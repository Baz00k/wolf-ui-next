# Launch marks say `cpu_first.needs_gpu` but not which `NeedsGpu` reason or element caused it

<!-- Filed as https://github.com/anomalyco/rune/issues/4541; fixed upstream in #4544 (`eaaf368d2`), picked up with the bump to `554c6fd6`. Review notes for us are at the bottom, below the line. -->

**Rev:** `35244aa0bb7c02251a071d966881741c55d17c58` (also unchanged at `40da3c0d`, the head of `dev` on 2026-12-09).
**Platform:** Linux (Wayland), Windows; any platform with a CPU-first window.

## Problem

When the first frame of a CPU-first window contains something `CpuPainter` can't draw, the window
waits for the GPU before it shows anything. On a machine with only a software Vulkan device
(lavapipe) that wait was 1.3 s in our app, against about 10 ms for a CPU first frame.

The app can see that this happened: `rune::marks::marks()` contains `cpu_first.needs_gpu` and
`gpu.window.start` right after `frame.first.masks`. It can't see why. Neither the marks, the notes
(`rune::marks::notes()`), `RUNE_GPU_LOG=1` nor `RUNE_PERF_WARN` name the `NeedsGpu` reason or the
element. Finding the cause meant reading `Scene::needs_gpu` and bisecting the view; in our case
it was two 26 pt icon glyphs that used `El::rotate` on rounded bars (`NeedsGpu::TurnedLayer`).

## Minimal repro

Any CPU-first window whose first view turns a plain box:

```rust
use rune::{App, AppSpec, Color, el};

fn main() {
    App::new(AppSpec::new("needs gpu", (800.0, 600.0), || (), |_, _| {
        el().w_full().h_full().child(el().size(200.0, 24.0).radius(12.0).fill(Color::WHITE).rotate(0.7))
    }))
    .on_ready(|_| {
        eprintln!("{:?}", rune::marks::marks().iter().map(|(n, _)| *n).collect::<Vec<_>>());
        eprintln!("{:?}", rune::marks::notes());
    })
    .run();
}
```

Run with `RUNE_GPU_LOG=1 RUNE_PERF_WARN=1`.

## Expected

Something that names the reason, for example a note
`("cpu_first.needs_gpu", "TurnedLayer")`, and with `RUNE_GPU_LOG=1` or `RUNE_PERF_WARN=1` a line
such as `rune: the first frame needs the GPU (TurnedLayer, element "logout/head"); it waits for
the GPU instead of showing a CPU frame`.

## Actual

The marks list contains `cpu_first.needs_gpu`; `notes()` has only `adapter=…`; `RUNE_GPU_LOG`
prints the adapter and "the window is the GPU's from here". Nothing names the reason or the element.

## Where

- `crates/rune/src/window/linux/cpu_frame.rs:406-437`: the `Err(why)` arm has the `NeedsGpu` value
  and records only `crate::marks::mark_once(&NEEDS_GPU, "cpu_first.needs_gpu")` (line 433).
- `crates/rune/src/window/win32/cpu_frame.rs` (the `NeedsGpuFrameAction::WaitForGpu` path,
  `window/win32/handover.rs:167-178`) has the same information and records no reason either.
- `crates/rune/src/render/cpu_boot.rs:273-296` (`Scene::needs_gpu`) finds the first instance that
  needs the GPU; the instance index is known there but dropped.

## Suggested fix

1. In the `Err(why)` arms, add `crate::marks::note("cpu_first.needs_gpu", why.name())` with a
   `const fn name(self) -> &'static str` on `NeedsGpu` (notes are `&'static str` pairs, so no
   allocation), once per window like the mark.
2. Under `RUNE_GPU_LOG=1` (and as a `RUNE_PERF_WARN` launch warning), print the reason, and when
   the paint build can map the offending instance back to a node, the node's key. For
   `TurnedLayer` that is the node `open_turned_layer` was called for
   (`runtime/paint/build.rs:584`).
3. Mention in the `CpuFirst` docs which features make the first frame wait for the GPU, and that
   on software-only machines the wait is the GPU's whole pipeline build.

## Related

- #2068 (closed): CPU renderer choice and staying on it with a software adapter.
- #3300 (closed): Windows CPU-first handover paints effect slots blank; touches the same
  `NeedsGpu` handling.
- #2469 (closed): web CPU canvas silently froze on `NeedsGpu`; the same "silent" theme on web.

---

Review notes (not part of the issue):

- Duplicate search, `gh issue list -R anomalyco/rune --state all --search …` with:
  `cpu_first.needs_gpu`, `which element needs the GPU`, `NeedsGpu reason`, `launch marks needs_gpu`,
  `perf warn CPU first GPU handover reason`, plus the searches listed in
  `cpu-painter-turned-leaf-box.md`. No duplicate.
- The repro snippet compiles at our pin (`cargo check` as a temporary example). The marks it
  prints are the ones `examples/turned_box.rs` (compiled and run under Wolf's compositor) shows.
- Newer revisions (`865c50b0`..`40da3c0d`) don't touch this.
