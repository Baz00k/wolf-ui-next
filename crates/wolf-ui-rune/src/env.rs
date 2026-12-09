//! What Wolf hands the container through its environment: on/off flags and the persistent home.

use std::path::{Path, PathBuf};

/// Wolf's persistent per-client, per-app folder: it bind-mounts
/// `HOST_APPS_STATE_FOLDER/<client>/<app>` there in every app container it starts
/// (`sessions/common.cpp` in Wolf). This image runs as root, so `$HOME` is `/root`, which dies
/// with the container; anything that must outlive a session goes under this path instead.
pub const WOLF_APP_STATE_HOME: &str = "/home/retro";

/// `1`/`true`/`yes`/`on` or `0`/`false`/`no`/`off`, any case, surrounding spaces ignored.
/// Anything else is `None`, so the caller's default applies.
pub fn parse_flag(value: &str) -> Option<bool> {
    match value.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// The flag `key`, or `default` when it is unset or not a recognisable on/off value.
pub fn flag(key: &str, default: bool) -> bool {
    std::env::var(key)
        .ok()
        .and_then(|value| parse_flag(&value))
        .unwrap_or(default)
}

/// `$<xdg_key>/wolf-ui`, else `/home/retro/<home_dir>/wolf-ui`: the one rule for where Wolf UI
/// keeps files across sessions (`XDG_CONFIG_HOME` + `.config`, `XDG_CACHE_HOME` + `.cache`).
/// `$HOME` is deliberately not consulted (see [`WOLF_APP_STATE_HOME`]).
pub fn persistent_dir(
    get: impl Fn(&str) -> Option<String>,
    xdg_key: &str,
    home_dir: &str,
) -> PathBuf {
    get(xdg_key)
        .filter(|dir| !dir.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| Path::new(WOLF_APP_STATE_HOME).join(home_dir))
        .join("wolf-ui")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flags_are_trimmed_and_case_blind() {
        for on in ["1", "true", "TRUE", " yes ", "On\n"] {
            assert_eq!(parse_flag(on), Some(true), "{on:?}");
        }
        for off in ["0", "False", " no", "OFF "] {
            assert_eq!(parse_flag(off), Some(false), "{off:?}");
        }
        for unknown in ["", "  ", "maybe", "2"] {
            assert_eq!(parse_flag(unknown), None, "{unknown:?}");
        }
    }

    #[test]
    fn persistent_dirs_prefer_xdg_then_wolfs_home() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |key: &str| {
                pairs
                    .iter()
                    .find(|(k, _)| *k == key)
                    .map(|(_, v)| v.to_string())
            }
        };
        assert_eq!(
            persistent_dir(
                env(&[("XDG_CONFIG_HOME", "/cfg")]),
                "XDG_CONFIG_HOME",
                ".config"
            ),
            PathBuf::from("/cfg/wolf-ui")
        );
        assert_eq!(
            persistent_dir(
                env(&[("XDG_CONFIG_HOME", " "), ("HOME", "/root")]),
                "XDG_CONFIG_HOME",
                ".config"
            ),
            PathBuf::from("/home/retro/.config/wolf-ui")
        );
    }
}
