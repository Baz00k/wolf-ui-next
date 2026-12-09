//! What the admin lets players change from Wolf UI. Everything is off unless named.
//!
//! The admin lists capabilities in one env var on the Wolf UI app in Wolf's `config.toml`:
//!
//! ```toml
//! env = [ "WOLF_UI_SETTINGS=device,sounds,update" ]
//! ```
//!
//! | Name | Shows |
//! | --- | --- |
//! | `device` | This device's controller type, mouse speed and scroll speed |
//! | `sounds` | The interface sounds switch |
//! | `update` | Updating the Wolf UI image |
//! | `pairing` | Approving new Moonlight clients by PIN |
//!
//! Unset or empty: nothing, and the profiles screen has no settings cog, like the original Wolf
//! UI. Unknown names are logged and skipped. `WOLF_UI_SETTINGS_ENABLED=true` (the flag this
//! replaced) still works and means `device,sounds,update`; pairing changes who can stream from
//! the server, so it is never turned on by anything but its own name.
//!
//! Each capability is a grant token that only [`Permissions`] can make. The settings page draws a
//! section only from its token, and the actions behind a section take the token as an argument,
//! so a screen can't show or run something the admin didn't allow by forgetting a check.

/// The capability list.
pub const SETTINGS_ENV: &str = "WOLF_UI_SETTINGS";
/// The single on/off flag `WOLF_UI_SETTINGS` replaced.
pub const LEGACY_SETTINGS_ENABLED_ENV: &str = "WOLF_UI_SETTINGS_ENABLED";

/// Changing this device's Wolf client settings is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeviceGrant(());
/// Turning interface sounds on and off is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SoundsGrant(());
/// Updating the Wolf UI image is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UpdateGrant(());
/// Approving new Moonlight clients is allowed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairingGrant(());

/// The capabilities this Wolf UI was started with. `Default` is none.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Permissions {
    pub device: Option<DeviceGrant>,
    pub sounds: Option<SoundsGrant>,
    pub update: Option<UpdateGrant>,
    pub pairing: Option<PairingGrant>,
}

/// One capability by name, for parsing and logs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Capability {
    Device,
    Sounds,
    Update,
    Pairing,
}

impl Capability {
    pub const ALL: [Self; 4] = [Self::Device, Self::Sounds, Self::Update, Self::Pairing];

    pub fn name(self) -> &'static str {
        match self {
            Self::Device => "device",
            Self::Sounds => "sounds",
            Self::Update => "update",
            Self::Pairing => "pairing",
        }
    }

    fn parse(name: &str) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|capability| capability.name().eq_ignore_ascii_case(name))
    }
}

impl Permissions {
    /// Nothing allowed: the default, and what a missing or empty config means.
    pub fn none() -> Self {
        Self::default()
    }

    /// Every capability, for scenes and tests that show the whole page.
    #[cfg(any(test, feature = "dev-scenes"))]
    pub fn all() -> Self {
        Self::only(&Capability::ALL)
    }

    /// Exactly `capabilities`.
    pub fn only(capabilities: &[Capability]) -> Self {
        let mut permissions = Self::none();
        for capability in capabilities {
            permissions.allow(*capability);
        }
        permissions
    }

    /// Read [`SETTINGS_ENV`] (or the legacy flag) and log anything that was not understood.
    pub fn from_env() -> Self {
        let list = std::env::var(SETTINGS_ENV).ok();
        let legacy = std::env::var(LEGACY_SETTINGS_ENABLED_ENV).ok();
        let (permissions, problems) = Self::parse(list.as_deref(), legacy.as_deref());
        for problem in &problems {
            tracing::warn!("{problem}");
        }
        tracing::info!(enabled = %permissions.names(), "settings permissions");
        permissions
    }

    /// Parse the env values. Never fails: unknown entries come back as messages for the log.
    pub fn parse(list: Option<&str>, legacy: Option<&str>) -> (Self, Vec<String>) {
        let mut problems = Vec::new();
        let Some(list) = list else {
            let permissions = match legacy {
                Some(value) if crate::env::parse_flag(value) == Some(true) => {
                    Self::only(&[Capability::Device, Capability::Sounds, Capability::Update])
                }
                _ => Self::none(),
            };
            return (permissions, problems);
        };
        if legacy.is_some() {
            problems.push(format!(
                "{LEGACY_SETTINGS_ENABLED_ENV} is ignored because {SETTINGS_ENV} is set"
            ));
        }
        let mut permissions = Self::none();
        for entry in list
            .split(|c: char| c == ',' || c.is_whitespace())
            .filter(|entry| !entry.is_empty())
        {
            match Capability::parse(entry) {
                Some(capability) => permissions.allow(capability),
                None => problems.push(format!(
                    "{SETTINGS_ENV}: unknown entry {entry:?} skipped; expected any of {}",
                    Capability::ALL.map(Capability::name).join(", ")
                )),
            }
        }
        (permissions, problems)
    }

    /// Whether anything at all is allowed: the settings cog shows only then.
    pub fn any(&self) -> bool {
        *self != Self::none()
    }

    /// The allowed capability names, comma separated (`"none"` when empty), for logs.
    pub fn names(&self) -> String {
        let names: Vec<_> = Capability::ALL
            .into_iter()
            .filter(|capability| self.allows(*capability))
            .map(Capability::name)
            .collect();
        if names.is_empty() {
            "none".to_string()
        } else {
            names.join(",")
        }
    }

    pub fn allows(&self, capability: Capability) -> bool {
        match capability {
            Capability::Device => self.device.is_some(),
            Capability::Sounds => self.sounds.is_some(),
            Capability::Update => self.update.is_some(),
            Capability::Pairing => self.pairing.is_some(),
        }
    }

    fn allow(&mut self, capability: Capability) {
        match capability {
            Capability::Device => self.device = Some(DeviceGrant(())),
            Capability::Sounds => self.sounds = Some(SoundsGrant(())),
            Capability::Update => self.update = Some(UpdateGrant(())),
            Capability::Pairing => self.pairing = Some(PairingGrant(())),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(list: Option<&str>, legacy: Option<&str>) -> Permissions {
        Permissions::parse(list, legacy).0
    }

    #[test]
    fn nothing_is_allowed_by_default() {
        assert_eq!(parse(None, None), Permissions::none());
        assert!(!parse(None, None).any());
        assert!(!parse(Some(""), None).any());
        assert!(!parse(Some(" , "), None).any());
        assert!(!parse(None, Some("false")).any());
        assert_eq!(Permissions::none().names(), "none");
    }

    #[test]
    fn each_capability_is_enabled_on_its_own() {
        for capability in Capability::ALL {
            let permissions = parse(Some(capability.name()), None);
            assert!(permissions.any());
            for other in Capability::ALL {
                assert_eq!(
                    permissions.allows(other),
                    other == capability,
                    "{} enables only itself, not {}",
                    capability.name(),
                    other.name()
                );
            }
        }
    }

    #[test]
    fn lists_accept_commas_spaces_and_any_case() {
        let permissions = parse(Some("Device, sounds  UPDATE,pairing"), None);
        assert_eq!(permissions, Permissions::all());
        assert_eq!(permissions.names(), "device,sounds,update,pairing");
    }

    #[test]
    fn unknown_entries_are_reported_and_skipped_without_failing() {
        let (permissions, problems) = Permissions::parse(Some("sounds,all,pair"), None);
        assert_eq!(permissions, Permissions::only(&[Capability::Sounds]));
        assert_eq!(problems.len(), 2, "{problems:?}");
        assert!(problems[0].contains("\"all\""), "{problems:?}");
        assert!(problems[1].contains("expected any of device, sounds, update, pairing"));
    }

    #[test]
    fn the_legacy_flag_means_everything_but_pairing() {
        let permissions = parse(None, Some("true"));
        assert!(permissions.device.is_some());
        assert!(permissions.sounds.is_some());
        assert!(permissions.update.is_some());
        assert!(
            permissions.pairing.is_none(),
            "pairing is only ever enabled by name"
        );
    }

    #[test]
    fn the_list_wins_over_the_legacy_flag_and_says_so() {
        let (permissions, problems) = Permissions::parse(Some("pairing"), Some("true"));
        assert_eq!(permissions, Permissions::only(&[Capability::Pairing]));
        assert_eq!(problems.len(), 1);
        let (permissions, _) = Permissions::parse(Some(""), Some("true"));
        assert!(
            !permissions.any(),
            "an empty list is an explicit nothing, not a fallback to the legacy flag"
        );
    }
}
