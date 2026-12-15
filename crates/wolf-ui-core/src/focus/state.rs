use std::cell::Cell;
use std::collections::HashMap;

use super::scroll::{ScrollTarget, reveal_target};
use super::search::{Area, nearest, nearest_to};
use super::{NavDirection, Rect};

/// One element of a layout read, borrowed from the caller's own element type.
#[derive(Debug, Clone, Copy)]
pub struct Node<'a> {
    pub key: Option<&'a str>,
    /// The element's place in the tree: `/`-joined, unique in one read, and every ancestor's path
    /// is a prefix of it.
    pub path: &'a str,
    pub rect: Rect,
    /// Takes focus: shown and enabled.
    pub focusable: bool,
    pub focused: bool,
    /// Behind an open modal.
    pub inert: bool,
    /// Leaving the tree: gone as far as focus is concerned.
    pub exiting: bool,
    /// Whether the element is a scroll viewport on the x and y axes.
    pub scroll_axes: [bool; 2],
    /// How far its enclosing scroll viewports carry it: `rect` sits this much left and up of its
    /// unscrolled place.
    pub scrolled: [f32; 2],
    /// The Confirm verb the control declares: the footer's Confirm hint.
    pub confirm: Option<&'a str>,
}

/// Which keyed wrappers in a layout read decide where its controls belong.
#[derive(Debug, Clone, Copy)]
pub struct Scope<'a> {
    /// The key of the screen on show's content wrapper.
    pub content: &'a str,
    /// The key prefix every screen's content wrapper shares.
    pub content_prefix: &'a str,
    /// The key of the header layer.
    pub header: &'a str,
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

/// A focus asked for and not yet seen realized. An ask resolves when the change that made it
/// commits; until then the ask is newer than the realized focus, and afterwards the realized
/// focus is the truth.
#[derive(Debug, Default)]
enum PendingFocus {
    #[default]
    None,
    /// Resolved when the asking change commits.
    NextCommit(String),
    /// Survives any number of commits until an element with the key shows. Still the product's
    /// intent while the screen only offers a placeholder.
    WhenShown(String),
}

impl PendingFocus {
    fn key(&self) -> Option<&str> {
        match self {
            Self::None => None,
            Self::NextCommit(key) | Self::WhenShown(key) => Some(key),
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
/// The caller reports what the UI realized (`realized`: the key the UI has focused right now),
/// builds of the view ([`Focus::committing`]) and layout reads ([`Focus::store`]); the methods
/// answer where focus goes. A read must describe the frame on screen when it is stored.
#[derive(Debug, Default)]
pub struct Focus {
    /// The last key focus moved to or was seen on: the ring the views draw.
    current: Option<String>,
    /// The ask the UI has not confirmed yet.
    pending: PendingFocus,
    /// How many view commits have been built. Interior mutability because views build from shared
    /// state.
    commits: Cell<u64>,
    /// `commits` when focus was last asked for. Until the count grows past it the ask has not
    /// committed, so the realized focus and element reads describe the frame before it.
    asked_in: u64,
    /// `commits` when `items` was read. A later commit may have added, enabled or re-ordered
    /// controls without moving a box, so the snapshot is only trusted while this is current.
    stored_in: u64,
    /// Focusable rects from the last snapshot, in tree order.
    items: Vec<Candidate>,
    /// Whether `items` reflects a finished layout (false before the first snapshot).
    snapped: bool,
    /// Scroll padding per viewport key, declared by the screen.
    scroll_margins: HashMap<String, f32>,
}

impl Focus {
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

    /// A view commit is being built. Asks made before it resolve in it.
    pub fn committing(&self) {
        self.commits.set(self.commits.get().wrapping_add(1));
    }

    /// View commits built so far.
    pub fn commits(&self) -> u64 {
        self.commits.get()
    }

    /// Record an ask for `key`. A `when_shown` ask survives commits until the element exists.
    pub fn ask(&mut self, key: String, when_shown: bool) {
        self.current = Some(key.clone());
        self.asked_in = self.commits.get();
        self.pending = if when_shown {
            PendingFocus::WhenShown(key)
        } else {
            PendingFocus::NextCommit(key)
        };
    }

    /// Whether the change that last asked for focus has committed.
    fn ask_committed(&self) -> bool {
        self.commits.get() > self.asked_in
    }

    /// Whether a `when_shown` ask is still waiting for its control.
    pub fn awaiting_shown(&self) -> bool {
        matches!(self.pending, PendingFocus::WhenShown(_))
    }

    /// Drop the outstanding ask: it belongs to a screen that is being left.
    pub fn cancel_ask(&mut self) {
        self.pending = PendingFocus::None;
    }

    /// `key` is focused as far as the product is concerned, with no ask outstanding (a tap that
    /// focused by itself, a closed dialog handing focus back to its opener).
    pub fn mirror(&mut self, key: String) {
        self.current = Some(key);
        self.pending = PendingFocus::None;
    }

    /// `key` is being activated. `ask`: the caller asks for focus on it in the same change,
    /// because the realized focus lags.
    pub fn activate(&mut self, key: String, ask: bool) {
        self.current = Some(key);
        if ask {
            self.asked_in = self.commits.get();
        }
    }

    /// Settle a pending ask against the realized focus. Within the change that asked, the ask is
    /// newer than the realized focus and stays the origin; after that change commits, the realized
    /// focus is authoritative — it may be our key, or another control something else focused since.
    pub fn reconcile(&mut self, realized: Option<&str>) {
        let Some(pending) = self.pending.key() else {
            return;
        };
        if self.ask_committed() {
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

    /// The key focus should act from: an ask still waiting for its commit, else the realized
    /// focus, else the last key seen.
    pub fn origin(&self, realized: Option<&str>) -> Option<String> {
        self.pending
            .key()
            .or(realized)
            .or(self.current.as_deref())
            .map(str::to_owned)
    }

    /// Store a layout read of the frame on screen as the snapshot. `node` describes one of
    /// `elements`. Returns false when the read belongs to another screen and was ignored.
    pub fn store<'e, E>(
        &mut self,
        elements: &'e [E],
        node: impl Fn(&'e E) -> Node<'e>,
        scope: Scope<'_>,
    ) -> bool {
        // The frame that swaps screens still lists the outgoing content wrapper while that tree
        // unmounts, and its body controls belong to the screen the user left. Only controls inside
        // *this* screen's wrapper (plus the shared header, footer and dialog chrome outside every
        // wrapper) are current geometry.
        let own_content = elements
            .iter()
            .map(&node)
            .find(|e| e.key == Some(scope.content))
            .map(|e| e.path);
        let content_paths: Vec<&str> = elements
            .iter()
            .map(&node)
            .filter(|e| {
                e.key
                    .is_some_and(|key| key.starts_with(scope.content_prefix))
            })
            .map(|e| e.path)
            .collect();
        // A read that does not show this screen's wrapper at all is delayed from the screen that
        // was left. A view rendered without the shell (unit tests, scenes drawing a body directly)
        // has no wrapper for any screen, and is accepted.
        if own_content.is_none() && !content_paths.is_empty() {
            return false;
        }
        let header = elements
            .iter()
            .map(&node)
            .find(|e| e.key == Some(scope.header))
            .map(|e| e.path);
        self.items.clear();
        // Ancestor walks go by the unique element path.
        let by_path: HashMap<&str, usize> = elements
            .iter()
            .enumerate()
            .map(|(index, element)| (node(element).path, index))
            .collect();
        let node_at = |path: &str| by_path.get(path).and_then(|&i| elements.get(i)).map(&node);
        for e in elements.iter().map(&node) {
            if !e.focusable || e.exiting {
                continue;
            }
            if !(e.rect[2] > 0.5 && e.rect[3] > 0.5) {
                continue;
            }
            let Some(key) = e.key else {
                continue;
            };
            if let Some(own) = own_content
                && content_paths
                    .iter()
                    .any(|content| *content != own && within_path(e.path, content))
            {
                continue;
            }
            let area = if header.is_some_and(|header| within_path(e.path, header)) {
                Area::Header
            } else {
                Area::Body
            };
            self.items.push(Candidate {
                key: key.to_owned(),
                rect: e.rect,
                area,
                inert: e.inert,
                scroll: reveal_target(&e, node_at, &self.scroll_margins),
                confirm: e.confirm.map(str::to_owned),
            });
        }
        // Adopt focus the UI moved itself (pointer press, Tab traversal), but not from a read
        // taken before our own ask committed, and not while a `when_shown` ask is still owed: the
        // UI's loading fallback would replace the card the ask is waiting for.
        if self.ask_committed()
            && let Some(focused) = elements
                .iter()
                .map(&node)
                .find(|e| e.focused)
                .and_then(|e| e.key)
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
        self.stored_in = self.commits.get();
        true
    }

    /// Whether a snapshot was stored since the last [`Focus::invalidate`].
    pub fn snapped(&self) -> bool {
        self.snapped
    }

    /// Whether the snapshot describes the frame on screen: read, and no view commit since.
    fn fresh(&self) -> bool {
        self.snapped && self.stored_in == self.commits.get()
    }

    /// Whether `key` is a candidate in the snapshot. An open modal traps focus: what lies behind
    /// it is not.
    pub fn has(&self, key: &str, modal_open: bool) -> bool {
        let allow_inert = !modal_open;
        self.items
            .iter()
            .any(|i| i.key == key && (!i.inert || allow_inert))
    }

    /// Drop the geometry snapshot: the elements it describes belong to a screen that is no
    /// longer showing. Only the rects go.
    pub fn invalidate(&mut self) {
        self.items.clear();
        self.snapped = false;
    }

    /// The snapshot's first candidate.
    pub fn first(&self, modal_open: bool) -> Option<String> {
        let allow_inert = !modal_open;
        self.items
            .iter()
            .find(|i| !i.inert || allow_inert)
            .map(|i| i.key.clone())
    }

    /// The first candidate to focus. With none, nothing is focused any more.
    pub fn first_or_blur(&mut self, modal_open: bool) -> Option<String> {
        let first = self.first(modal_open);
        if first.is_none() {
            self.current = None;
        }
        first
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
        match nearest(&self.items, origin, dir, !modal_open) {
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
            Some(origin) => nearest(&self.items, &origin, dir, !modal_open).map(str::to_owned),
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

    /// Where focus goes after a dialog closed, once the close has committed and a read of it is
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
            .or_else(|| was.and_then(|rect| nearest_to(&self.items, rect, !modal_open)))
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
            // deduping against `current` would make hovering that control again a no-op. An ask
            // not committed yet counts as shown.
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

/// Whether `path` is `root` or one of its descendants (element paths are `/`-joined).
fn within_path(path: &str, root: &str) -> bool {
    path == root
        || (path.len() > root.len()
            && path.starts_with(root)
            && path.as_bytes()[root.len()] == b'/')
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
