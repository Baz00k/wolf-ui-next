//! Where focus goes when a screen is shown, one policy for every screen: back to the control the
//! user left there, else the screen's entry control once the screen has laid out. While that
//! control is still loading the screen's first candidate stands in for it.

use std::collections::HashMap;
use std::hash::Hash;

use super::state::Focus;

#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum Entry {
    /// Placed on the screen's first laid-out frame. The app starts here.
    #[default]
    Owed,
    /// A scene starts with this key focused: placed on the first laid-out frame instead of the
    /// screen's own entry control.
    Seeded(String),
    /// The first candidate stands in while the entry control is loading.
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

/// Where the entry focus a screen owes comes from.
#[derive(Debug, PartialEq, Eq)]
pub enum OwedEntry {
    /// A scene's seed ([`Focus::seed`]).
    Seeded(String),
    /// The screen's own entry control.
    Screen,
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
    /// the screen owes its entry focus.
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

    /// The entry focus the screen still owes, placed by its first laid-out frame with
    /// [`Focus::place_entry`]. `None` once placed.
    pub fn owed_entry(&self) -> Option<OwedEntry> {
        match &self.screens.entry {
            Entry::Fallback | Entry::Placed => None,
            Entry::Seeded(key) => Some(OwedEntry::Seeded(key.clone())),
            Entry::Owed => Some(OwedEntry::Screen),
        }
    }

    /// Place the owed entry focus on `key`, the seed or the screen's entry control. Returns the
    /// key to focus; `None` when the entry control is not there yet, and the screen's
    /// remembered control or first candidate stands in ([`Focus::restore`]) until
    /// [`Focus::entry_shown`] or [`Focus::standing_in`] hands over.
    pub fn place_entry(&mut self, key: Option<String>) -> Option<String> {
        self.screens.entry = if key.is_some() {
            Entry::Placed
        } else {
            Entry::Fallback
        };
        key
    }

    /// The screen's entry control showed after its first frame: whether it takes focus. It does
    /// while focus is owed or a stand-in holds it, not once the user or a scene placed it.
    pub fn entry_shown(&mut self) -> bool {
        let takes = matches!(self.screens.entry, Entry::Owed | Entry::Fallback);
        if takes {
            self.screens.entry = Entry::Placed;
        }
        takes
    }

    /// Whether the first candidate stands in for an entry control still loading. Once the
    /// control exists it takes over: [`Focus::entry_placed`], then ask for it until it shows.
    pub fn standing_in(&self) -> bool {
        self.screens.entry == Entry::Fallback
    }

    /// Something placed the screen's focus on purpose (a library landing, a dialog opening), so
    /// no entry focus is owed any more.
    pub fn entry_placed(&mut self) {
        self.screens.entry = Entry::Placed;
    }

    /// Whether the screen's first laid-out frame placed its entry focus or a stand-in.
    pub fn entry_settled(&self) -> bool {
        matches!(self.screens.entry, Entry::Fallback | Entry::Placed)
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
