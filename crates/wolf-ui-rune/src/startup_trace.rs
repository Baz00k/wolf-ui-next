//! Opt-in launch timeline (`WOLF_UI_STARTUP_TRACE=<seconds>`), for measuring launch → first
//! visible frame under Wolf's compositor (`docs/measurements.md`).
//!
//! Prints Rune's launch marks (`rune::marks`) plus our own, in ms since process start, once,
//! `<seconds>` after launch. Unset: one env lookup, no thread, nothing else.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Call first thing in `main`.
pub fn start() {
    let Some(after) = std::env::var("WOLF_UI_STARTUP_TRACE")
        .ok()
        .and_then(|v| v.parse::<f64>().ok())
    else {
        return;
    };
    let now = Instant::now();
    let wall = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    // Process start on the monotonic clock (kernel start time), so pre-main work shows too.
    let age = rune::process_age().unwrap_or_default();
    let origin = now.checked_sub(age).unwrap_or(now);
    rune::marks::mark("app.main");
    let _ = std::thread::Builder::new()
        .name("startup-trace".into())
        .spawn(move || {
            std::thread::sleep(Duration::from_secs_f64(after));
            let mut lines = format!(
                "STARTUP_TRACE main_wall_ns={} process_age_at_main_ms={:.1}\n",
                wall.as_nanos(),
                age.as_secs_f64() * 1e3
            );
            let mut marks = rune::marks::marks();
            marks.sort_by_key(|(_, at)| *at);
            for (name, at) in marks {
                let ms = at.saturating_duration_since(origin).as_secs_f64() * 1e3;
                lines.push_str(&format!("STARTUP_TRACE {ms:9.1} ms  {name}\n"));
            }
            for (name, v) in rune::marks::metrics() {
                lines.push_str(&format!("STARTUP_TRACE metric {name}={v}\n"));
            }
            for (k, v) in rune::marks::notes() {
                lines.push_str(&format!("STARTUP_TRACE note {k}={v}\n"));
            }
            eprint!("{lines}");
        });
}

/// Records an app step in the same timeline (no-op cost when tracing is off: one lock, once).
pub fn mark(name: &'static str) {
    rune::marks::mark(name);
}
