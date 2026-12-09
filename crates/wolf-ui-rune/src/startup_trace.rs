//! Opt-in launch timeline (`WOLF_UI_STARTUP_TRACE=<seconds>`), for measuring launch → first
//! visible frame under Wolf's compositor (`docs/measurements.md`).
//!
//! Prints Rune's launch marks (`rune::marks`) plus our own, in ms since process start, once,
//! `<seconds>` after launch. Unset: one env lookup, no thread, nothing else.
//!
//! With tracing on, `WOLF_UI_STARTUP_TRACE_PROFILE=<profile id>` also opens that profile's apps
//! grid as soon as services start, so a harness without input can time the grid's covers
//! (`images.apps_grid_settled`). Ignored when tracing is off.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

static ENABLED: AtomicBool = AtomicBool::new(false);

/// Whether `WOLF_UI_STARTUP_TRACE` is on (set once by [`start`]).
pub fn enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Opens `WOLF_UI_STARTUP_TRACE_PROFILE`'s apps grid when tracing is on. Call once services run.
pub fn open_profile(s: &mut crate::state::State, tx: &mut rune::Tx) {
    if !enabled() {
        return;
    }
    let Some(profile_id) = std::env::var("WOLF_UI_STARTUP_TRACE_PROFILE")
        .ok()
        .filter(|id| !id.is_empty())
    else {
        return;
    };
    crate::screens::navigate(s, tx, crate::state::Screen::ProfileApps { profile_id });
}

/// `WOLF_UI_STARTUP_TRACE`'s delay. Anything that is not a finite, non-negative number of
/// seconds (`-1`, `NaN`, `inf`, `soon`) leaves tracing off instead of panicking the trace thread.
fn parse_delay(value: &str) -> Option<Duration> {
    Duration::try_from_secs_f64(value.trim().parse().ok()?).ok()
}

/// Call first thing in `main`.
pub fn start() {
    let Some(after) = std::env::var("WOLF_UI_STARTUP_TRACE")
        .ok()
        .and_then(|v| parse_delay(&v))
    else {
        return;
    };
    ENABLED.store(true, Ordering::Relaxed);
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
            std::thread::sleep(after);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_finite_non_negative_delays_turn_tracing_on() {
        assert_eq!(parse_delay("2.5"), Some(Duration::from_millis(2500)));
        assert_eq!(parse_delay(" 0 "), Some(Duration::ZERO));
        for bad in ["-1", "NaN", "inf", "-inf", "1e400", "soon", ""] {
            assert_eq!(parse_delay(bad), None, "{bad:?}");
        }
    }
}
