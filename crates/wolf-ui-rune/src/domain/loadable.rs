//! The async-data shape every screen renders: nothing yet, loading, ready, or an error message.

/// Ported from the Dioxus app's `use_resource(...)` states: screens can always tell loading,
/// empty/ready and failed apart, instead of drawing a blank screen on error.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Loadable<T> {
    #[default]
    NotLoaded,
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Loadable<T> {
    #[cfg(test)]
    pub fn is_not_loaded(&self) -> bool {
        matches!(self, Self::NotLoaded)
    }

    pub fn is_loading(&self) -> bool {
        matches!(self, Self::Loading)
    }

    #[cfg(test)]
    pub fn is_ready(&self) -> bool {
        matches!(self, Self::Ready(_))
    }

    /// The data, when loaded.
    pub fn ready(&self) -> Option<&T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    pub fn ready_mut(&mut self) -> Option<&mut T> {
        match self {
            Self::Ready(value) => Some(value),
            _ => None,
        }
    }

    /// The error message, when failed.
    #[cfg(test)]
    pub fn error(&self) -> Option<&str> {
        match self {
            Self::Failed(message) => Some(message),
            _ => None,
        }
    }

    pub fn set_ready(&mut self, value: T) {
        *self = Self::Ready(value);
    }

    pub fn set_failed(&mut self, message: impl Into<String>) {
        *self = Self::Failed(message.into());
    }

    pub fn set_loading(&mut self) {
        *self = Self::Loading;
    }

    #[cfg(test)]
    pub fn map<U>(self, map: impl FnOnce(T) -> U) -> Loadable<U> {
        match self {
            Self::NotLoaded => Loadable::NotLoaded,
            Self::Loading => Loadable::Loading,
            Self::Ready(value) => Loadable::Ready(map(value)),
            Self::Failed(message) => Loadable::Failed(message),
        }
    }
}

/// A [`Loadable`] that can be refreshed: what the screen shows, plus whether a request for it is
/// out. "Ready while refreshing" is modelled here once, so a refresh never stacks a second request
/// and never swaps data that is on screen for a placeholder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote<T> {
    /// What the screen renders. Seeding it directly (fixtures, tests) is fine.
    pub data: Loadable<T>,
    in_flight: bool,
}

impl<T> Default for Remote<T> {
    fn default() -> Self {
        Self {
            data: Loadable::NotLoaded,
            in_flight: false,
        }
    }
}

impl<T> Remote<T> {
    /// Start a request. Ready data stays on screen while it refreshes; anything else shows
    /// loading. Returns false, changing nothing, while a request is already out.
    pub fn start(&mut self) -> bool {
        if self.in_flight {
            return false;
        }
        self.in_flight = true;
        if !matches!(self.data, Loadable::Ready(_)) {
            self.data.set_loading();
        }
        true
    }

    /// Land the request's result. A failed refresh keeps the last good data (only an empty section
    /// shows the error), so a hiccup never takes rows, and the focus on them, off the screen.
    pub fn land(&mut self, result: Result<T, String>) {
        self.in_flight = false;
        match result {
            Ok(value) => self.data.set_ready(value),
            Err(message) => {
                if !matches!(self.data, Loadable::Ready(_)) {
                    self.data.set_failed(message);
                }
            }
        }
    }

    pub fn in_flight(&self) -> bool {
        self.in_flight
    }
}

#[cfg(test)]
mod tests {
    use super::{Loadable, Remote};

    #[test]
    fn a_remote_never_stacks_requests_and_refreshes_without_a_placeholder() {
        let mut remote = Remote::<u8>::default();
        assert!(remote.start());
        assert!(remote.data.is_loading());
        assert!(!remote.start(), "one request at a time");
        remote.land(Ok(1));
        assert_eq!(remote.data.ready(), Some(&1));
        assert!(!remote.in_flight());

        assert!(remote.start());
        assert_eq!(
            remote.data.ready(),
            Some(&1),
            "ready data stays while refreshing"
        );
        remote.land(Err("offline".into()));
        assert_eq!(remote.data.ready(), Some(&1), "a failed refresh keeps it");

        let mut empty = Remote::<u8>::default();
        empty.start();
        empty.land(Err("offline".into()));
        assert_eq!(
            empty.data.error(),
            Some("offline"),
            "nothing to keep: the error shows"
        );
    }

    #[test]
    fn defaults_to_not_loaded() {
        let value: Loadable<u8> = Loadable::default();
        assert!(value.is_not_loaded());
        assert!(!value.is_loading());
        assert!(!value.is_ready());
        assert_eq!(value.ready(), None);
        assert_eq!(value.error(), None);
    }

    #[test]
    fn ready_holds_the_value() {
        let mut value = Loadable::Loading;
        value.set_ready(7u8);
        assert!(value.is_ready());
        assert_eq!(value.ready(), Some(&7));
        assert_eq!(value.error(), None);
    }

    #[test]
    fn failed_holds_the_message() {
        let mut value = Loadable::<u8>::Loading;
        value.set_failed("Wolf is offline.");
        assert_eq!(value.error(), Some("Wolf is offline."));
        assert_eq!(value.ready(), None);
        assert!(!value.is_ready());
    }

    #[test]
    fn map_keeps_state_while_transforming_data() {
        let value = Loadable::Ready(2u8).map(|value| value * 3);
        assert_eq!(value.ready(), Some(&6));
        assert_eq!(
            Loadable::<u8>::Loading.map(|value| value * 3),
            Loadable::Loading
        );
        assert_eq!(
            Loadable::<u8>::Failed("nope".to_string()).map(|value| value * 3),
            Loadable::Failed("nope".to_string())
        );
    }
}
