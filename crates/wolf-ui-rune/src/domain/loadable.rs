//! The async-data shape every screen renders: nothing yet, loading, ready, or an error message.

/// Screens can always tell loading, empty/ready and failed apart, instead of drawing a blank
/// screen on error.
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

    #[cfg(any(test, feature = "dev-scenes"))]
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
/// out. "Ready while refreshing" is modelled here once, for every screen's data, so a refresh
/// never stacks a second request and never swaps data that is on screen for a placeholder: going
/// back to a screen shows what it showed before, at once, while it refreshes quietly.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Remote<T> {
    /// What the screen renders. Seeding it directly (fixtures, tests) is fine.
    pub data: Loadable<T>,
    in_flight: bool,
}

impl<T> Default for Remote<T> {
    fn default() -> Self {
        Loadable::NotLoaded.into()
    }
}

/// Seed data with no request out (fixtures, scenes, tests).
impl<T> From<Loadable<T>> for Remote<T> {
    fn from(data: Loadable<T>) -> Self {
        Self {
            data,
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

    /// Start a request in the background: nothing on screen changes (an error stays up with its
    /// Retry, ready data stays as it is) until it lands. For refreshes nobody asked for, a timer's
    /// or an event's. Returns false, changing nothing, while a request is already out.
    pub fn refresh(&mut self) -> bool {
        if self.in_flight {
            return false;
        }
        self.in_flight = true;
        true
    }

    pub fn in_flight(&self) -> bool {
        self.in_flight
    }
}

impl<T: PartialEq> Remote<T> {
    /// Land the request's result. A failed refresh keeps the last good data (only an empty section
    /// shows the error), so a hiccup never takes rows, and the focus on them, off the screen.
    /// Returns whether what the screen shows changed: an identical refresh redraws nothing.
    pub fn land(&mut self, result: Result<T, String>) -> bool {
        if result.is_err() && matches!(self.data, Loadable::Ready(_)) {
            self.in_flight = false;
            return false;
        }
        self.replace(result)
    }

    /// Land a result that replaces whatever is on screen, a failed refresh included: for data
    /// that must not pretend Wolf is healthy once it is not (the apps library, whose actions
    /// would all fail). Returns whether what the screen shows changed.
    pub fn replace(&mut self, result: Result<T, String>) -> bool {
        self.in_flight = false;
        let next = match result {
            Ok(value) => Loadable::Ready(value),
            Err(message) => Loadable::Failed(message),
        };
        if self.data == next {
            return false;
        }
        self.data = next;
        true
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
    fn landing_reports_whether_the_screen_changed() {
        let mut remote = Remote::from(Loadable::Ready(1u8));
        assert!(remote.start());
        assert!(!remote.land(Ok(1)), "an identical refresh changes nothing");
        assert!(!remote.in_flight());
        assert!(remote.start());
        assert!(!remote.land(Err("offline".into())), "the data stays");
        assert!(remote.start());
        assert!(remote.land(Ok(2)));
        assert_eq!(remote.data.ready(), Some(&2));
    }

    #[test]
    fn replace_shows_a_failed_refresh() {
        let mut remote = Remote::from(Loadable::Ready(1u8));
        assert!(remote.start());
        assert!(remote.replace(Err("offline".into())));
        assert_eq!(remote.data.error(), Some("offline"));
        assert!(!remote.in_flight());
        assert!(remote.start());
        assert!(
            remote.data.is_loading(),
            "a retry from the error shows loading"
        );
        assert!(remote.replace(Ok(1)));
        assert!(remote.start());
        assert!(
            !remote.replace(Ok(1)),
            "an identical library changes nothing"
        );
    }

    #[test]
    fn a_background_refresh_changes_nothing_on_screen_until_it_lands() {
        let mut remote = Remote::<u8>::from(Loadable::Failed("offline".into()));
        assert!(remote.refresh());
        assert_eq!(remote.data.error(), Some("offline"), "the error stays up");
        assert!(!remote.refresh(), "one request at a time");
        assert!(!remote.start(), "shared with visible loads");
        assert!(remote.replace(Ok(1)));
        assert!(!remote.in_flight());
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
