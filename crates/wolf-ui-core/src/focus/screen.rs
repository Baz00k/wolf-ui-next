//! Where focus goes when a screen is shown, one policy for every screen: back to the control the
//! user left there, else the screen's entry control as soon as its data exists. While that data
//! loads nothing is focused: a press must not reach the header chrome around the placeholder. A
//! screen that loaded without an entry control (an empty library) focuses its first candidate.

use std::collections::HashMap;
use std::hash::Hash;

use super::state::Focus;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum Entry {
    /// Waiting for the screen's entry control. The app starts here.
    #[default]
    Owed,
    /// A scene starts with this key focused: placed on the first laid-out frame instead of the
    /// screen's own entry control.
    Seeded(String),
    /// The first candidate stands in: the screen loaded without an entry control.
    Fallback,
    /// Remembered focus was restored, or the entry control (or a dialog) took focus.
    Placed,
}

/// Each screen's focus memory and the entry focus the shown screen still owes.
#[derive(Debug)]
pub(super) struct Screens<S> {
    entry: Entry,
    /// Last focused key per screen, so going back restores it.
    remembered: HashMap<S, String>,
}

impl<S> Default for Screens<S> {
    fn default() -> Self {
        Self {
            entry: Entry::default(),
            remembered: HashMap::new(),
        }
    }
}

/// Whether the first candidate may stand in for the screen's focus, decided as a read arrives
/// and before it is stored: storing it may settle the very ask the stand-in must not replace.
#[must_use]
#[derive(Debug)]
pub struct StandIn {
    claimed: bool,
}

impl<S: Eq + Hash + Clone> Focus<S> {
    /// `screen` is shown. Returns the control remembered there, asked for until it shows (a burst
    /// of keys continues from it even while the screen is still loading). With none remembered,
    /// the screen owes its entry focus and nothing is focused until it is placed.
    pub fn enter(&mut self, screen: &S) -> Option<String> {
        self.invalidate();
        match self.screens.remembered.get(screen).cloned() {
            Some(key) => {
                self.screens.entry = Entry::Placed;
                self.ask_when_shown(key.clone());
                Some(key)
            }
            None => {
                self.screens.entry = Entry::Owed;
                self.blur();
                None
            }
        }
    }

    /// Focus `key` and remember it as `screen`'s focus.
    pub fn land(&mut self, screen: &S, key: &str) {
        if self.screens.remembered.get(screen).map(String::as_str) != Some(key) {
            self.screens
                .remembered
                .insert(screen.clone(), key.to_owned());
        }
        self.ask(key.to_owned());
    }

    /// Remember `key` as the focus to restore when `screen` is shown again, without moving focus.
    pub fn remember(&mut self, screen: &S, key: String) {
        self.screens.remembered.insert(screen.clone(), key);
    }

    /// Forget `screen`'s remembered focus, so its next visit starts on its entry control.
    pub fn forget(&mut self, screen: &S) {
        self.screens.remembered.remove(screen);
    }

    /// Put focus back on `screen`'s remembered control: returns it, asked for until it shows.
    /// With none, the screen's first candidate stands in, from a read of its laid-out frame
    /// ([`Focus::stand_in`]); the snapshot may still describe the screen before.
    pub fn restore(&mut self, screen: &S) -> Option<String> {
        self.invalidate();
        let key = self.screens.remembered.get(screen).cloned()?;
        self.ask_when_shown(key.clone());
        Some(key)
    }
}

impl<S> Focus<S> {
    /// A scene starts with `key` focused: the views draw it from the first frame, and the
    /// screen's first laid-out frame places it in place of the entry control.
    pub fn seed(&mut self, key: String) {
        self.mirror(key.clone());
        self.screens.entry = Entry::Seeded(key);
    }

    /// The seed the screen's first laid-out frame focuses, once.
    pub fn take_seed(&mut self) -> Option<String> {
        let Entry::Seeded(key) = &self.screens.entry else {
            return None;
        };
        let key = key.clone();
        self.screens.entry = Entry::Placed;
        Some(key)
    }

    /// Whether the screen's entry control takes focus once it exists. Not once the user or a
    /// scene placed it.
    pub fn awaiting_entry(&self) -> bool {
        matches!(self.screens.entry, Entry::Owed | Entry::Fallback)
    }

    /// The screen loaded without an entry control: whether its first candidate should stand in
    /// ([`Focus::restore`]). Once per visit, so a later layout leaves focus where the user moved
    /// it.
    pub fn stand_in_for_entry(&mut self) -> bool {
        let owed = self.screens.entry == Entry::Owed;
        if owed {
            self.screens.entry = Entry::Fallback;
        }
        owed
    }

    /// Something placed the screen's focus on purpose (a library landing, a dialog opening), so
    /// no entry focus is owed any more.
    pub fn entry_placed(&mut self) {
        self.screens.entry = Entry::Placed;
    }

    /// Take as a read for a stand-in arrives, before storing it.
    pub fn stand_in(&self) -> StandIn {
        StandIn {
            claimed: self.awaiting_shown(),
        }
    }

    /// The first candidate, to stand in for the screen's focus. Nothing while a control claimed
    /// focus until it shows (a library landing before its first frame), because the stand-in
    /// would replace that claim. With no candidate, nothing is focused any more.
    pub fn place_stand_in(&mut self, stand_in: StandIn, modal_open: bool) -> Option<String> {
        if stand_in.claimed {
            return None;
        }
        let first = self.first(modal_open);
        if first.is_none() {
            self.blur();
        }
        first
    }
}
