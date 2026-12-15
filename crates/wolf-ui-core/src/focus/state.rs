use std::cell::Cell;
use std::collections::HashMap;

use super::screen::Screens;
use super::scroll::{ScrollTarget, reveal_target};
use super::search::{Area, nearest, nearest_to};
use super::{NavDirection, Rect};

/// One control the view layer drew that takes focus: shown, enabled and keyed, on the screen
/// on show or in the chrome around it.
#[derive(Debug, Clone, Copy)]
pub struct Control<'a> {
    pub key: &'a str,
    pub rect: Rect,
    pub area: Area,
    /// Behind an open modal.
    pub inert: bool,
    /// The Confirm verb the control declares: the footer's Confirm hint.
    pub confirm: Option<&'a str>,
    /// How far its enclosing scroll viewports carry it: `rect` sits this much left and up of its
    /// unscrolled place.
    pub scrolled: [f32; 2],
    /// The nearest scroll viewport around it, which reveals it when focus lands.
    pub viewport: Option<Viewport<'a>>,
}

/// A scroll viewport, as a control inside it sees it.
#[derive(Debug, Clone, Copy)]
pub struct Viewport<'a> {
    /// Names the viewport to scroll, and the margin [`Focus::set_scroll_margin`] declared for it.
    pub key: &'a str,
    pub rect: Rect,
    /// As [`Control::scrolled`], for the viewport itself inside any outer viewport.
    pub scrolled: [f32; 2],
    /// Whether it scrolls on the x and y axes.
    pub axes: [bool; 2],
}

/// One focusable element as of the last snapshot.
#[derive(Debug, Clone)]
pub(super) struct Candidate {
    pub(super) key: String,
    pub(super) rect: Rect,
    pub(super) area: Area,
    /// Behind an open modal. Geometry is kept (the screen underneath does not move), but candidacy
    /// depends on the product's modal state at move time, so a closed dialog's screen is reachable
    /// before the next read clears the flag.
    pub(super) inert: bool,
    pub(super) scroll: Option<ScrollTarget>,
    confirm: Option<String>,
}

/// A focus asked for and not yet seen realized. An ask resolves in the next frame the view layer
/// builds; until then the ask is newer than the realized focus, and afterwards the realized focus
/// is the truth.
#[derive(Debug, Default)]
enum PendingFocus {
    #[default]
    None,
    /// Resolved by the next frame the view layer builds.
    NextBuild(String),
    /// Survives any number of built frames until a control with the key shows. Still the product's
    /// intent while the screen only offers a placeholder.
    WhenShown(String),
}

impl PendingFocus {
    fn key(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::NextBuild(key) | Self::WhenShown(key) => Some(key),
        }
    }
}

/// What an arrow press does.
#[derive(Debug, PartialEq, Eq)]
pub enum Navigation {
    /// Focus this key.
    Move(String),
    /// Nothing that way: focus stays.
    Edge,
    /// The snapshot does not describe the frame on screen, or lacks the origin: store a read of
    /// the frame, then [`Focus::navigate_read`].
    Reread,
}

/// Which pointer event asks for the control under it.
#[derive(Debug, Clone, Copy)]
pub enum Pointer {
    Hover,
    Press { touch: bool },
}

/// What a pointer over a control does to focus.
#[derive(Debug, PartialEq, Eq)]
pub enum PointerFocus {
    /// Focus stays where it is.
    Stay,
    /// The control is focused already, or focuses itself: [`Focus::mirror`] it.
    Mirror,
    /// Ask for focus on the control, without revealing it.
    Land,
}

/// Page the scroll viewport around `key` by `step` pages.
#[derive(Debug, PartialEq, Eq)]
pub struct PageTarget {
    pub key: String,
    pub step: i32,
}

/// The product's focus and the snapshot it navigates from.
///
/// The caller reports what the view layer realized (`realized`: the key it has focused right now),
/// each frame it builds ([`Focus::building`]) and reads of the frame on screen ([`Focus::store`]);
/// the methods answer where focus goes. A read must describe the frame on screen when it is
/// stored.
///
/// `S` names a screen: each screen remembers its own focus ([`Focus::enter`]).
#[derive(Debug)]
pub struct Focus<S> {
    /// The last key focus moved to or was seen on: the ring the views draw.
    current: Option<String>,
    /// The ask the UI has not confirmed yet.
    pending: PendingFocus,
    /// How many frames the view layer has built. Interior mutability because views build from
    /// shared state.
    builds: Cell<u64>,
    /// `builds` when focus was last asked for. Until the count grows past it the ask has not been
    /// built, so the realized focus and reads describe the frame before it.
    asked_in: u64,
    /// `builds` when `items` was read. A later build may have added, enabled or re-ordered
    /// controls without moving a box, so the snapshot is only trusted while this is current.
    stored_in: u64,
    /// Focusable rects from the last snapshot, in tree order.
    items: Vec<Candidate>,
    /// Whether `items` reflects a finished layout (false before the first snapshot).
    snapped: bool,
    /// Scroll padding per viewport key, declared by the screen.
    scroll_margins: HashMap<String, f32>,
    pub(super) screens: Screens<S>,
}

impl<S> Default for Focus<S> {
    fn default() -> Self {
        Self {
            current: None,
            pending: PendingFocus::None,
            builds: Cell::default(),
            asked_in: 0,
            stored_in: 0,
            items: Vec::new(),
            snapped: false,
            scroll_margins: HashMap::new(),
            screens: Screens::default(),
        }
    }
}

impl<S> Focus<S> {
    /// The key focus is on, as far as the product knows. Views can style with it.
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// The snapshot's keys and rects, in tree order.
    pub fn candidates(&self) -> impl Iterator<Item = (&str, Rect)> {
        self.items.iter().map(|item| (item.key.as_str(), item.rect))
    }

    /// The Confirm verb `key` declared in the last snapshot.
    pub fn confirm_of(&self, key: &str) -> Option<&str> {
        self.items
            .iter()
            .find(|item| item.key == key)?
            .confirm
            .as_deref()
    }

    /// Where `key` was drawn in the last snapshot.
    pub fn rect_of(&self, key: &str) -> Option<Rect> {
        self.items
            .iter()
            .find(|item| item.key == key)
            .map(|item| item.rect)
    }

    /// How `key` is revealed when focus lands on it: `None` when the snapshot has no scroll
    /// viewport around it.
    pub fn reveal(&self, key: &str) -> Option<ScrollTarget> {
        self.items
            .iter()
            .find(|item| item.key == key)
            .and_then(|item| item.scroll.clone())
    }

    /// The view layer is building a frame from the product state. Asks made before it resolve in
    /// it.
    pub fn building(&self) {
        self.builds.set(self.builds.get().wrapping_add(1));
    }

    /// How many frames the view layer has built: a caller waiting for the frame a change builds
    /// compares it with the count when it asked.
    pub fn builds(&self) -> u64 {
        self.builds.get()
    }

    /// Record an ask for `key` that the next built frame resolves.
    pub fn ask(&mut self, key: String) {
        self.record_ask(PendingFocus::NextBuild(key));
    }

    /// Record an ask for `key` that survives built frames until the control shows.
    pub fn ask_when_shown(&mut self, key: String) {
        self.record_ask(PendingFocus::WhenShown(key));
    }

    fn record_ask(&mut self, pending: PendingFocus) {
        self.current = pending.key().map(str::to_owned);
        self.asked_in = self.builds.get();
        self.pending = pending;
    }

    /// Whether a frame has been built since focus was last asked for.
    fn ask_built(&self) -> bool {
        self.builds.get() > self.asked_in
    }

    /// Whether a `when_shown` ask is still waiting for its control.
    pub(super) fn awaiting_shown(&self) -> bool {
        matches!(self.pending, PendingFocus::WhenShown(_))
    }

    /// The screen is being left: drop the snapshot of its controls and the outstanding ask,
    /// which belong to it.
    pub fn leave(&mut self) {
        self.invalidate();
        self.pending = PendingFocus::None;
    }

    /// `key` is focused as far as the product is concerned, with no ask outstanding (a tap that
    /// focused by itself, a closed dialog handing focus back to its opener).
    pub fn mirror(&mut self, key: String) {
        self.current = Some(key);
        self.pending = PendingFocus::None;
    }

    /// Nothing is focused any more.
    pub(super) fn blur(&mut self) {
        self.current = None;
    }

    /// `key` is being activated. `ask`: the caller asks for focus on it in the same change,
    /// because the realized focus lags.
    pub fn activate(&mut self, key: String, ask: bool) {
        self.current = Some(key);
        if ask {
            self.asked_in = self.builds.get();
        }
    }

    /// Settle a pending ask against the realized focus. Until a frame is built, the ask is newer
    /// than the realized focus and stays the origin; after that the realized focus is
    /// authoritative: it may be our key, or another control something else focused since.
    pub fn reconcile(&mut self, realized: Option<&str>) {
        let Some(pending) = self.pending.key() else {
            return;
        };
        if self.ask_built() {
            if let Some(focused) = realized
                && self.current.as_deref() != Some(focused)
            {
                self.current = Some(focused.to_owned());
            }
            self.pending = PendingFocus::None;
        } else if Some(pending) == realized {
            self.pending = PendingFocus::None;
        }
    }

    /// The key focus should act from: an ask still waiting for its frame, else the realized focus,
    /// else the last key seen.
    pub fn origin(&self, realized: Option<&str>) -> Option<String> {
        self.pending
            .key()
            .or(realized)
            .or(self.current.as_deref())
            .map(str::to_owned)
    }

    /// Store a read of the frame on screen as the snapshot: its `controls` in tree order, and
    /// `shown`, the key the view layer draws focused in it.
    pub fn store<'a>(
        &mut self,
        controls: impl IntoIterator<Item = Control<'a>>,
        shown: Option<&str>,
    ) {
        self.items.clear();
        for control in controls {
            // Collapsed to nothing: not shown, so not a target.
            if !(control.rect[2] > 0.5 && control.rect[3] > 0.5) {
                continue;
            }
            self.items.push(Candidate {
                key: control.key.to_owned(),
                rect: control.rect,
                area: control.area,
                inert: control.inert,
                scroll: reveal_target(&control, &self.scroll_margins),
                confirm: control.confirm.map(str::to_owned),
            });
        }
        // Adopt focus the view layer moved itself (pointer press, Tab traversal), but not from a
        // read taken before our own ask was built, and not while a `when_shown` ask is still owed:
        // a loading stand-in would replace the control the ask is waiting for.
        if self.ask_built()
            && let Some(focused) = shown
            && (self.pending.key() == Some(focused) || !self.awaiting_shown())
        {
            // The ask landed (or something else was focused instead): either way it is no longer
            // pending, and the realized focus is the product's focus.
            self.pending = PendingFocus::None;
            if self.current.as_deref() != Some(focused) {
                self.current = Some(focused.to_owned());
            }
        }
        self.snapped = true;
        self.stored_in = self.builds.get();
    }

    /// Whether a snapshot was stored since the screen's focus was last reset.
    pub fn snapped(&self) -> bool {
        self.snapped
    }

    /// Whether the snapshot describes the frame on screen: read, and no frame built since.
    fn fresh(&self) -> bool {
        self.snapped && self.stored_in == self.builds.get()
    }

    /// Whether `key` is a candidate in the snapshot. An open modal traps focus: what lies behind
    /// it is not.
    pub fn has(&self, key: &str, modal_open: bool) -> bool {
        self.items
            .iter()
            .any(|i| i.key == key && i.live(modal_open))
    }

    /// Drop the geometry snapshot: the elements it describes belong to a screen that is no
    /// longer showing. Only the rects go.
    pub(super) fn invalidate(&mut self) {
        self.items.clear();
        self.snapped = false;
    }

    pub fn first(&self, modal_open: bool) -> Option<String> {
        self.items
            .iter()
            .find(|i| i.live(modal_open))
            .map(|i| i.key.clone())
    }

    /// Where an arrow in `dir` from `origin` goes, from the snapshot.
    pub fn navigate(
        &self,
        origin: Option<&str>,
        dir: NavDirection,
        modal_open: bool,
    ) -> Navigation {
        let Some(origin) = origin else {
            return Navigation::Reread;
        };
        if !(self.fresh() && self.has(origin, modal_open)) {
            return Navigation::Reread;
        }
        match nearest(&self.items, origin, dir, modal_open) {
            Some(key) => Navigation::Move(key.to_owned()),
            None => Navigation::Edge,
        }
    }

    /// [`Focus::navigate`] once a fresh read is stored: from `origin` (the origin as of the press)
    /// if it is still a candidate, else from the focus the read adopted, else onto the first
    /// candidate.
    pub fn navigate_read(
        &self,
        origin: Option<String>,
        dir: NavDirection,
        modal_open: bool,
    ) -> Option<String> {
        let origin = origin
            .filter(|k| self.has(k, modal_open))
            .or_else(|| self.current.clone().filter(|k| self.has(k, modal_open)));
        match origin {
            Some(origin) => nearest(&self.items, &origin, dir, modal_open).map(str::to_owned),
            None => self.first(modal_open),
        }
    }

    /// Whether focus can land on `key` from the snapshot as it stands, without a read.
    pub fn lands_now(&self, key: &str, modal_open: bool) -> bool {
        self.fresh() && self.has(key, modal_open)
    }

    /// Once a fresh read is stored: `key` if it is a candidate, else the first candidate.
    pub fn key_or_first(&self, key: String, modal_open: bool) -> Option<String> {
        if self.has(&key, modal_open) {
            Some(key)
        } else {
            self.first(modal_open)
        }
    }

    /// Where focus goes after a dialog closed, once the close has been built and a read of it is
    /// stored. `landed`: the read shows a focused control.
    ///
    /// Nothing when focus landed or a claim made since is waiting for its control. Otherwise the
    /// live product focus, else the live control nearest `was` (where the opener was drawn), else
    /// `entry` (the screen's entry control) if it is live, else the first candidate. Never a dead
    /// key.
    pub fn return_target(
        &self,
        landed: bool,
        was: Option<Rect>,
        modal_open: bool,
        entry: impl FnOnce() -> Option<String>,
    ) -> Option<String> {
        if landed || self.awaiting_shown() {
            return None;
        }
        let live = |key: &String| self.has(key, modal_open);
        self.current
            .clone()
            .filter(live)
            .or_else(|| was.and_then(|rect| nearest_to(&self.items, rect, modal_open)))
            .or_else(|| entry().filter(live))
            .or_else(|| self.first(modal_open))
    }

    /// What `pointer` over the control `key` does. `shown`: the control the UI draws focused when
    /// the pointer event arrived.
    pub fn pointer(&self, pointer: Pointer, key: &str, shown: Option<&str>) -> PointerFocus {
        match pointer {
            // Compare with the focus the UI actually shows, not the product's last-known key. A
            // press on the background blurs the UI's focus and a pointer press hides its ring,
            // while `current` still names the control (so the next arrow resumes from it):
            // deduping against `current` would make hovering that control again a no-op. A pending
            // ask counts as shown.
            Pointer::Hover => {
                if shown != Some(key) && self.pending.key() != Some(key) {
                    PointerFocus::Land
                } else {
                    PointerFocus::Stay
                }
            }
            Pointer::Press { touch: true } => PointerFocus::Mirror,
            // A press always lands, even on a control asked for a moment ago: the UI's own press
            // focus would otherwise drop that ask's ring.
            Pointer::Press { touch: false } => {
                if shown == Some(key) {
                    PointerFocus::Mirror
                } else {
                    PointerFocus::Land
                }
            }
        }
    }

    /// Page `pages` (by sign) around the realized focus, else the product focus. `None` for no
    /// pages or with nothing focused, i.e. nothing to scroll around.
    pub fn page_target(&self, pages: i32, realized: Option<&str>) -> Option<PageTarget> {
        if pages == 0 {
            return None;
        }
        let key = realized
            .map(str::to_owned)
            .or_else(|| self.current.clone())?;
        Some(PageTarget {
            key,
            step: pages.signum(),
        })
    }

    /// Declare the padding a scroll viewport keeps between a revealed element and its edge.
    pub fn set_scroll_margin(&mut self, viewport: String, margin: f32) {
        self.scroll_margins.insert(viewport, margin.max(0.0));
    }
}

impl Candidate {
    /// Whether focus can reach it: an open modal traps focus, so what lies behind it is not.
    pub(super) fn live(&self, modal_open: bool) -> bool {
        !self.inert || !modal_open
    }
}

#[cfg(test)]
impl Candidate {
    pub(super) fn new(key: &str, rect: Rect, area: Area) -> Self {
        Self {
            key: key.to_owned(),
            rect,
            area,
            inert: false,
            scroll: None,
            confirm: None,
        }
    }
}
