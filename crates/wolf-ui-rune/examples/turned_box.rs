//! Upstream-issue repro (docs/upstream-issues/cpu-painter-turned-leaf-box.md): one turned plain
//! box on the first screen sends Rune's CPU-first first frame to the GPU.
//!
//!   REPRO_ROTATE=1 ./turned_box   # bar turned 0.7 rad: first frame waits for the GPU
//!   REPRO_ROTATE=0 ./turned_box   # same bar upright: first frame from the CPU painter
//!
//! Prints Rune's launch marks (ms since process start) 3 s after launch.

use rune::{App, AppSpec, Color, El, el};

fn view(_: &(), _: &mut rune::Cx<()>) -> El {
    let turn = std::env::var("REPRO_ROTATE").map_or(true, |v| v != "0");
    let bar = el()
        .absolute(380.0, 280.0)
        .size(200.0, 24.0)
        .radius(12.0)
        .fill(Color::WHITE);
    let bar = if turn { bar.rotate(0.7) } else { bar };
    el().w_full()
        .h_full()
        .fill(Color {
            r: 0.1,
            g: 0.1,
            b: 0.1,
            a: 1.0,
        })
        .child(bar)
}

fn main() {
    let start = std::time::Instant::now() - rune::process_age().unwrap_or_default();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs(3));
        let mut marks = rune::marks::marks();
        marks.sort_by_key(|(_, at)| *at);
        for (name, at) in marks {
            eprintln!(
                "{:8.1} ms  {name}",
                at.saturating_duration_since(start).as_secs_f64() * 1e3
            );
        }
    });
    App::new(AppSpec::new("turned box", (1920.0, 1080.0), || (), view))
        .full_screen(true)
        .run();
}
