//! Wolf UI's own preferences (things Wolf does not store), in one small JSON file under the
//! container's persistent home: `$XDG_CONFIG_HOME/wolf-ui/preferences.json`, else
//! `/home/retro/.config/wolf-ui/preferences.json` ([`crate::env::persistent_dir`]). Not `$HOME`:
//! the image runs as root and `/root` is gone when the session ends.
//!
//! Kept apart from any cache: deleting a cache must never reset a player's choices. The file is
//! read once when services start (after the first frame) and written only when the player
//! changes a preference, through a temp file and a rename so a crash cannot leave half a file.
//! Missing, unreadable or unknown content means defaults; unknown keys are ignored so builds of
//! different ages can share the file. Headless runs and tests have no path and never touch disk.

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::state::State;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Preferences {
    /// Navigate / select / back blips (`crate::audio`).
    pub ui_sounds: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self { ui_sounds: true }
    }
}

/// The preferences in effect and where they are saved (`None`: never written).
#[derive(Debug, Default)]
pub struct PreferencesState {
    pub values: Preferences,
    path: Option<PathBuf>,
}

impl PreferencesState {
    /// Read the file at the environment's path. Called once from `state::start_services`.
    pub fn load_from_env() -> Self {
        let path = path_from_env(|key| std::env::var(key).ok());
        let values = read(&path);
        Self {
            values,
            path: Some(path),
        }
    }
}

/// `$XDG_CONFIG_HOME/wolf-ui/preferences.json`, else
/// `/home/retro/.config/wolf-ui/preferences.json`.
pub fn path_from_env(get: impl Fn(&str) -> Option<String>) -> PathBuf {
    crate::env::persistent_dir(get, "XDG_CONFIG_HOME", ".config").join("preferences.json")
}

fn read(path: &Path) -> Preferences {
    match std::fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).unwrap_or_else(|error| {
            tracing::warn!(path = %path.display(), %error, "ignoring unreadable preferences");
            Preferences::default()
        }),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Preferences::default(),
        Err(error) => {
            tracing::warn!(path = %path.display(), %error, "could not read preferences");
            Preferences::default()
        }
    }
}

fn write(path: &Path, values: &Preferences) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let json = serde_json::to_vec_pretty(values).map_err(std::io::Error::other)?;
    let temp = path.with_extension("json.tmp");
    std::fs::write(&temp, json)?;
    std::fs::rename(&temp, path)
}

/// Turn interface sounds on or off and save the choice.
pub fn set_ui_sounds(s: &mut State, _grant: crate::permissions::SoundsGrant, on: bool) {
    if s.preferences.values.ui_sounds == on {
        return;
    }
    s.preferences.values.ui_sounds = on;
    save(&s.preferences);
}

fn save(state: &PreferencesState) {
    let Some(path) = &state.path else {
        return;
    };
    // A ~20-byte write on a user press; failure only costs persistence, never the setting.
    if let Err(error) = write(path, &state.values) {
        tracing::warn!(path = %path.display(), %error, "could not save preferences");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn env(pairs: &'static [(&'static str, &'static str)]) -> impl Fn(&str) -> Option<String> {
        move |key: &str| {
            pairs
                .iter()
                .find(|(k, _)| *k == key)
                .map(|(_, v)| v.to_string())
        }
    }

    #[test]
    fn path_prefers_xdg_config_home() {
        assert_eq!(
            path_from_env(env(&[("XDG_CONFIG_HOME", "/cfg"), ("HOME", "/root")])),
            PathBuf::from("/cfg/wolf-ui/preferences.json")
        );
    }

    /// Wolf UI runs as root (`UNAME=root`, `gosu` sets `HOME=/root`), and `/root` dies with the
    /// container. Only `/home/retro` is Wolf's persistent per-client mount.
    #[test]
    fn preferences_live_in_wolfs_persistent_home_not_roots() {
        let root_home = |key: &str| (key == "HOME").then(|| "/root".to_string());
        assert_eq!(
            Option::<PathBuf>::from(path_from_env(root_home)),
            Some(PathBuf::from(
                "/home/retro/.config/wolf-ui/preferences.json"
            ))
        );
        assert_eq!(
            path_from_env(env(&[("XDG_CONFIG_HOME", "")])),
            PathBuf::from("/home/retro/.config/wolf-ui/preferences.json")
        );
    }

    #[test]
    fn round_trips_and_tolerates_missing_or_bad_files() {
        let dir = std::env::temp_dir().join(format!("wolf-ui-prefs-{}", std::process::id()));
        let path = dir.join("wolf-ui").join("preferences.json");
        let _ = std::fs::remove_dir_all(&dir);

        assert_eq!(
            read(&path),
            Preferences::default(),
            "missing file: defaults"
        );

        write(&path, &Preferences { ui_sounds: false }).expect("write");
        assert_eq!(read(&path), Preferences { ui_sounds: false });

        std::fs::write(&path, b"{\"ui_sounds\": false, \"future_key\": 3}").unwrap();
        assert_eq!(
            read(&path),
            Preferences { ui_sounds: false },
            "unknown keys are ignored"
        );

        std::fs::write(&path, b"not json").unwrap();
        assert_eq!(read(&path), Preferences::default(), "bad file: defaults");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn set_ui_sounds_without_a_path_changes_only_memory() {
        let mut s = State::default();
        assert!(s.preferences.values.ui_sounds, "sounds are on by default");
        set_ui_sounds(
            &mut s,
            crate::permissions::Permissions::all().sounds.unwrap(),
            false,
        );
        assert!(!s.preferences.values.ui_sounds);
    }
}
