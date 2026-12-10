//! The one focus system: spatial (2D) navigation between focusable elements for gamepad, arrow
//! keys and the remote.
//!
//! # Navigation rules
//!
//! * Candidates are the *visible* focusable elements: nonzero rect, not disabled, not `inert`.
//!   In Rune "focusable" is `El::focusable(true)`, and `ElementInfo` reports `focusable`,
//!   `inert`, `exiting`, `key`, and the drawn `rect` `[x, y, w, h]` (scroll offsets and springs
//!   included). The snapshot keeps inert elements' geometry (the screen under a dialog does not
//!   move); whether they are candidates is decided from the product's open-dialog state, so the
//!   instant a dialog closes its screen is navigable again, before the next commit re-flags it.
//! * A candidate must lie meaningfully in the pressed direction: its center must move by at
//!   least a quarter of the smaller element's size, and the direction to it must be within 60°
//!   of the arrow. Score is distance along the travel axis plus twice the perpendicular drift,
//!   so the visually nearest card in the row below wins over the next index.
//! * The frame has two ordered [`Area`]s, the header above the body (the old app's `top-bar` and
//!   `main` focus scopes). An arrow searches the origin's own area first, so Left / Right along
//!   the header reach the next header control even when a card below is nearer. Only when that
//!   area has nothing in the cone does it cross into the next area that way (Down / Right: header
//!   → body; Up / Left: body → header), with a wider 85° cone, and land on the nearest element
//!   there. When nothing there qualifies either, a last 85° pass searches the origin's own area.
//! * Focus is trapped in an open dialog. Rune does the trapping for us: `El::modal(true, ..)`
//!   makes everything outside the dialog `inert`, and inert elements are not candidates while a
//!   modal is open.
//!
//! Nearest neighbour in the direction, no wrapping at an edge, trapped in modals.
//!
//! # Rune API notes
//!
//! * `Tx::focus(key, ring)` focuses the first shown focusable element with that key and draws
//!   the focus ring when `ring`; `Tx::focused()` reads the current focus key, so pointer-clicked
//!   focus and gamepad-driven focus share one state. Rune focuses a focusable element on
//!   pointer press, which is our pointer/touch parity for free.
//! * `Tx::read_elements(|s, &[ElementInfo], tx| ..)` is the only way a handler can see geometry.
//!   It is deferred: the callback runs after the handler, before this change's view commit, and
//!   requests it makes (including `tx.focus`) land in the same commit. So a movement that has
//!   no snapshot yet resolves in one frame instead of being dropped.
//! * Rect reads are deferred, so `move_focus` keeps a small snapshot of focusables (key, drawn
//!   rect, and the offset its nearest scroll viewport needs) and does the neighbour search
//!   synchronously while that snapshot describes the frame on screen. `on_layout` observers on
//!   the shell content, dialogs and screen roots refresh it when a box moves or resizes, so a
//!   screen switch or dialog open is in the snapshot before the next press. A snapshot is only
//!   trusted until the next view commit: a commit can add, enable or re-order controls without
//!   moving any observed box (a section loading into same-height placeholder rows, a keypad's
//!   submit enabling, a grid re-sorting in place). Input after such a commit resolves from one
//!   deferred read of the presented frame, in the same frame, instead. Nothing runs per frame
//!   and idle cost is zero: the commit only bumps a counter.
//! * `Tx::scroll_to_glide(viewport, x, y, ScrollGlide::new().spring(motion::SCROLL).pre_jump(false))`
//!   animates the reveal. Rune's own `scroll_into_view` computes the same nearest placement but
//!   lands at once, so the snapshot precomputes the target and glides it on a 220 ms
//!   zero-bounce spring. A repeat keeps the glide's speed while it retargets, so holding a
//!   direction travels continuously instead of stepping. [`page`] scrolls by the page, and
//!   [`hover_at`] is pointer-move hover focus (no scroll, never for touch or a held drag).
//! * `Tx::send_key(KeyEvent)` delivers a key as if typed, routed through focus and the element's
//!   `on_press`. Rune presses a focused control on Space (`Key::Text(" ")`), or Return for
//!   text fields, so `activate_focused` synthesises that key rather than reaching into handlers
//!   (which have no public "press" entry point). The key comes back through `App::on_key_capture`
//!   once; [`FocusState::take_activation_echo`] recognises it so it is never dispatched twice.
//!   Identity, not a frame-time window: two real presses before the next frame both count.

use std::cell::Cell;
use std::collections::HashMap;

use rune::{ElementInfo, Key, KeyEvent, Mods, ScrollGlide, Tx};

use crate::state::{Screen, State};
use crate::theme::motion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDirection {
    Up,
    Down,
    Left,
    Right,
}

/// How far off the pressed direction a candidate may lie.
const MAX_NAVIGATION_ANGLE: f32 = std::f32::consts::FRAC_PI_3;
/// 85°: the wider cone used when the 60° one finds nothing, to reach ordered areas across an edge.
const MAX_REGION_FALLBACK_ANGLE: f32 = 85.0 * std::f32::consts::PI / 180.0;

/// Where a focusable sits in the frame, in reading order: arrows stay in the origin's area while
/// it has a control that way, then cross to the next area in the pressed direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Area {
    /// The shell's header layer (Back, settings, the apps filter, End session).
    Header,
    /// Everything else: the screen body, or an open dialog (the only candidates while it is).
    Body,
}

impl Area {
    /// The area an arrow crosses into when its own area has nothing in that direction.
    fn next(self, dir: NavDirection) -> Option<Self> {
        match (self, dir) {
            (Self::Header, NavDirection::Down | NavDirection::Right) => Some(Self::Body),
            (Self::Body, NavDirection::Up | NavDirection::Left) => Some(Self::Header),
            _ => None,
        }
    }
}

/// One focusable element as of the last snapshot: its authored key, drawn rect, and the
/// animated reveal (if any) its nearest scroll viewport needs for that rect.
#[derive(Debug, Clone)]
struct FocusItem {
    key: String,
    rect: [f32; 4],
    area: Area,
    /// Rune reports `inert` for everything behind an open modal. Geometry is kept (the screen
    /// underneath does not move), but candidacy depends on the product's modal state at move
    /// time: the instant a dialog closes, its screen is reachable again even before the next
    /// commit clears the flag.
    inert: bool,
    scroll: Option<ScrollTarget>,
    /// What Confirm does on the control, as it declared it
    /// ([`crate::ui::interactive::Confirm`]): the footer's Confirm hint.
    confirm: Option<String>,
}

/// One scroll reveal: the viewport to glide, and where its offsets should end.
#[derive(Debug, Clone)]
struct ScrollTarget {
    /// Viewport key (or path when unkeyed), the handle `Tx::scroll_to_glide` takes.
    viewport: String,
    /// Target `[x, y]` offsets. Axes the viewport does not scroll are ignored by Rune.
    offset: [f32; 2],
}

/// A focus this module asked Rune for and has not yet seen Rune report. Rune resolves an ask when
/// the change that made it commits, so until then the ask is newer than `Tx::focused()`; after
/// that commit Rune's realized focus is the truth (the asked key, or whatever took focus
/// instead).
#[derive(Debug, Default)]
enum PendingFocus {
    #[default]
    None,
    /// `Tx::focus`: Rune focuses the key, if it is shown, when the asking change commits.
    NextCommit(String),
    /// `Tx::focus_when_shown`: Rune keeps the ask through any number of commits until an element
    /// with the key shows. Still the product's intent while the screen only offers a placeholder
    /// (the loading header): nothing may replace it with a first candidate.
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

/// The screen-entry focus policy, one for every screen: on entering a screen, focus goes back to
/// the control the user left there ([`remember`]) or, with nothing remembered, to the screen's
/// entry control ([`crate::screens::entry_focus`]: the first persona card, the library's first
/// card, the settings entry row) once the screen has laid out. While that control does not exist
/// yet (the data is loading) the screen's first candidate holds focus, and the entry control
/// takes over when it lands.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum Entry {
    /// Owed: placed on the screen's first laid-out frame. The app starts here.
    #[default]
    Owed,
    /// A scene starts with this key focused: placed on the first laid-out frame instead of the
    /// screen's own entry control.
    #[cfg(any(test, feature = "dev-scenes"))]
    Seeded(String),
    /// The first candidate stands in while the entry control is loading.
    Fallback,
    /// Placed: remembered focus was restored, the entry control (or a dialog) took focus.
    Placed,
}

#[derive(Default)]
pub struct FocusState {
    /// The last key focus moved to or was seen on: the ring the views draw.
    current: Option<String>,
    /// The ask Rune has not confirmed yet.
    pending: PendingFocus,
    /// Where the current screen's entry focus stands.
    entry: Entry,
    /// How many view commits have been built ([`FocusState::committing`]). Interior mutability
    /// because the view builds with `&State`.
    commits: Cell<u64>,
    /// `commits` when this module last asked Rune for focus. Until the count grows past it, the
    /// change that asked has not committed: Rune's focus and any element read still describe the
    /// frame before the ask.
    asked_in: u64,
    /// `commits` when `items` was read. A later commit may have added, enabled or re-ordered
    /// controls without moving a box, so the snapshot is only trusted while this is current.
    stored_in: u64,
    /// Last focused key per screen (each profile's library has its own), so Back restores focus.
    remembered: HashMap<Screen, String>,
    /// Focusable rects from the last snapshot, in tree order.
    items: Vec<FocusItem>,
    /// Scroll padding per viewport key, declared by the screen.
    scroll_margins: HashMap<String, f32>,
    /// Whether `items` reflects a finished layout (false before the first snapshot).
    snapped: bool,
    /// The key `activate_focused` synthesised, waiting for its one echo through
    /// `input::on_key_capture`. Consumed by key identity, so a real press arriving before the
    /// next frame is never mistaken for it (and a frozen animation clock cannot strand it).
    activation_echo: Option<Key>,
    /// How many synthetic activation keys this module has sent. A test seam: one physical
    /// Confirm must produce exactly one, on every screen and inside dialogs.
    #[cfg(test)]
    pub activations: u64,
    /// How many element reads were stored into the snapshot. A test seam: an idle screen reads
    /// nothing, and a press reads at most once.
    #[cfg(test)]
    pub stores: u64,
}

impl FocusState {
    /// The key focus is on, as far as this module knows. Views can style with it.
    pub fn current(&self) -> Option<&str> {
        self.current.as_deref()
    }

    /// Test seam: the geometry snapshot's keyed rects, in tree order.
    #[cfg(test)]
    pub fn item_rects(&self) -> Vec<(String, [f32; 4])> {
        self.items
            .iter()
            .map(|item| (item.key.clone(), item.rect))
            .collect()
    }

    /// The Confirm verb `key` declared, from the last element snapshot, when it is a current
    /// focusable that promises one: the footer's Confirm hint.
    pub fn confirm_of(&self, key: &str) -> Option<&str> {
        self.items
            .iter()
            .find(|item| item.key == key)?
            .confirm
            .as_deref()
    }

    /// A scene starts with `key` focused: it is the focus the views draw from the first frame,
    /// and the screen's first laid-out frame focuses it in place of the screen's entry control.
    /// For scenes and tests (there is no frame to focus from during scene setup); the interactive
    /// path is [`focus_key`].
    #[cfg(any(test, feature = "dev-scenes"))]
    pub fn seed(&mut self, key: impl Into<String>) {
        let key = key.into();
        self.current = Some(key.clone());
        self.pending = PendingFocus::None;
        self.entry = Entry::Seeded(key);
    }

    /// A view commit is being built. The root views call this once per build; asks made before it
    /// resolve in it.
    pub fn committing(&self) {
        self.commits.set(self.commits.get().wrapping_add(1));
    }

    /// Record the key this module is asking Rune for. `when_shown` asks through
    /// `Tx::focus_when_shown`, which survives commits until the element exists.
    fn set_pending(&mut self, key: String, when_shown: bool) {
        self.current = Some(key.clone());
        self.asked_in = self.commits.get();
        self.pending = if when_shown {
            PendingFocus::WhenShown(key)
        } else {
            PendingFocus::NextCommit(key)
        };
    }

    /// Whether the change that last asked Rune for focus has committed.
    fn ask_committed(&self) -> bool {
        self.commits.get() > self.asked_in
    }

    /// `key` is focused as far as the product is concerned, with no ask outstanding (a tap Rune
    /// focused by itself, a closed dialog handing focus back to its opener).
    fn mirror(&mut self, key: String) {
        self.current = Some(key);
        self.pending = PendingFocus::None;
    }

    /// Settle a pending focus request against Rune. Within the change that asked, the ask is
    /// newer than `Tx::focused()` and stays the origin; once that change has committed, Rune's
    /// realized focus is authoritative — it may be our key, or another control something else
    /// focused since.
    fn reconcile(&mut self, tx: &Tx) {
        let Some(pending) = self.pending.key() else {
            return;
        };
        if self.ask_committed() {
            if let Some(focused) = tx.focused()
                && self.current.as_deref() != Some(focused)
            {
                self.current = Some(focused.to_owned());
            }
            self.pending = PendingFocus::None;
        } else if Some(pending) == tx.focused() {
            self.pending = PendingFocus::None;
        }
    }

    /// The key focus should act from: a request still waiting for Rune's commit, else Rune's
    /// realized focus, else the last key this module saw.
    fn origin(&self, tx: &Tx) -> Option<String> {
        self.pending
            .key()
            .or_else(|| tx.focused())
            .or(self.current.as_deref())
            .map(str::to_owned)
    }

    /// Whether the key now arriving through the window capture hook is the synthetic activation
    /// key `activate_focused` sent, taking that pending echo when it matches. The capture hook
    /// must then fall through so Rune presses the focused control; it is one press, not another
    /// Confirm, and never OS auto-repeat (the synthetic key has no key-up).
    pub fn take_activation_echo(&mut self, key: &Key) -> bool {
        if self.activation_echo.as_ref() == Some(key) {
            self.activation_echo = None;
            true
        } else {
            false
        }
    }

    fn store(&mut self, screen: &Screen, elements: &[ElementInfo]) {
        // The frame that swaps screens still lists the outgoing content wrapper while that tree
        // unmounts. Its body controls belong to the screen the user left, so only controls inside
        // *this* screen's content wrapper (plus the shared header, footer and dialog chrome that
        // sits outside every wrapper) are current geometry. A read that does not show this
        // screen's wrapper at all is a delayed layout read from the screen that was left: storing
        // it would let the next arrow resolve from controls that are gone.
        let own_content = content_path(screen, elements);
        let content_paths: Vec<&str> = elements
            .iter()
            .filter(|e| {
                e.key
                    .as_deref()
                    .is_some_and(|key| key.starts_with(crate::shell::CONTENT_PREFIX))
            })
            .map(|e| e.path.as_str())
            .collect();
        // A shell frame that does not contain this screen's wrapper at all is a delayed read
        // from the screen that was left. A view rendered without the shell (unit tests, scenes
        // that draw a screen body directly) has no wrapper for any screen, and is accepted.
        if own_content.is_none() && !content_paths.is_empty() {
            return;
        }
        let header = elements
            .iter()
            .find(|e| e.key.as_deref() == Some(crate::shell::HEADER_KEY))
            .map(|e| e.path.as_str());
        self.items.clear();
        // `ElementInfo::parent` indexes the tree, not this filtered slice, so ancestor walks go
        // by the unique element path instead.
        let by_path: HashMap<&str, usize> = elements
            .iter()
            .enumerate()
            .map(|(index, element)| (element.path.as_str(), index))
            .collect();
        for e in elements {
            if !e.focusable || e.exiting {
                continue;
            }
            if !(e.rect[2] > 0.5 && e.rect[3] > 0.5) {
                continue;
            }
            let Some(key) = e.key.as_deref() else {
                continue;
            };
            if let Some(own) = own_content
                && content_paths
                    .iter()
                    .any(|content| *content != own && within_path(&e.path, content))
            {
                continue;
            }
            let area = if header.is_some_and(|header| within_path(&e.path, header)) {
                Area::Header
            } else {
                Area::Body
            };
            self.items.push(FocusItem {
                key: key.to_owned(),
                rect: e.rect,
                area,
                inert: e.inert,
                scroll: reveal_target(elements, &by_path, e, &self.scroll_margins),
                confirm: e.description.clone(),
            });
        }
        // Adopt focus Rune moved itself (pointer press, Tab traversal) — but a snapshot read in
        // the same change as our own `tx.focus` (before its commit) still describes the frame
        // before it, so it must not undo the key this module just moved to. A
        // `focus_when_shown` ask still owed is also authoritative: Rune's fallback (the loading
        // screen's header) is not the product's focus, and adopting it would replace the card
        // the ask is waiting for. It is adopted once the ask itself lands.
        if self.ask_committed()
            && let Some(focused) = elements
                .iter()
                .find(|e| e.focused)
                .and_then(|e| e.key.as_deref())
            && (self.pending.key() == Some(focused)
                || !matches!(self.pending, PendingFocus::WhenShown(_)))
        {
            // The ask landed (or Rune focused something else instead): either way it is no
            // longer pending, and Rune's realized focus is the shared state's focus.
            self.pending = PendingFocus::None;
            if self.current.as_deref() != Some(focused) {
                self.current = Some(focused.to_owned());
            }
        }
        self.snapped = true;
        self.stored_in = self.commits.get();
        #[cfg(test)]
        {
            self.stores += 1;
        }
    }

    /// View commits built so far (a test seam for idle checks).
    #[cfg(test)]
    pub fn commits(&self) -> u64 {
        self.commits.get()
    }

    /// Whether the snapshot describes the frame on screen: read, and no view commit since.
    fn fresh(&self) -> bool {
        self.snapped && self.stored_in == self.commits.get()
    }

    fn has(&self, key: &str, allow_inert: bool) -> bool {
        self.items
            .iter()
            .any(|i| i.key == key && (!i.inert || allow_inert))
    }

    /// Drop the geometry snapshot: the elements it describes belong to a screen that is no
    /// longer showing. Remembered focus is untouched; only the rects are.
    fn invalidate(&mut self) {
        self.items.clear();
        self.snapped = false;
    }

    fn first(&self, allow_inert: bool) -> Option<String> {
        self.items
            .iter()
            .find(|i| !i.inert || allow_inert)
            .map(|i| i.key.clone())
    }
}

/// Move focus to the geometric neighbour in `dir`. Returns false at an edge (nothing moved).
pub fn move_focus(s: &mut State, tx: &mut Tx, dir: NavDirection) -> bool {
    // One focus model: a request this module made (not yet committed) wins, then Rune's
    // realized focus, then the last key seen. Starting from a copy Rune has not caught up to is
    // how an arrow press resolves from a control that is no longer the visible focus.
    s.focus.reconcile(tx);
    let origin = s.focus.origin(tx);

    if let Some(origin) = &origin {
        let allow_inert = !modal_open(s);
        if s.focus.fresh() && s.focus.has(origin, allow_inert) {
            return match nearest(&s.focus.items, origin, dir, allow_inert).map(str::to_owned) {
                Some(key) => {
                    land(s, tx, key);
                    true
                }
                None => false,
            };
        }
    }

    // No snapshot of the frame on screen (a commit since the last read, or focus is on a key the
    // snapshot does not have): read the presented frame after this handler, then move in the
    // same frame.
    read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
        s.focus.store(&s.screen, elements);
        let allow_inert = !modal_open(s);
        // The origin as of the press, else whatever the read adopted from Rune.
        let origin = origin.filter(|k| s.focus.has(k, allow_inert)).or_else(|| {
            s.focus
                .current
                .clone()
                .filter(|k| s.focus.has(k, allow_inert))
        });
        let target = match origin {
            Some(origin) => nearest(&s.focus.items, &origin, dir, allow_inert).map(str::to_owned),
            None => s.focus.first(allow_inert),
        };
        if let Some(key) = target {
            land(s, tx, key);
        }
    });
    true
}

/// Activate (press) the focused element, as Enter / gamepad A would. Returns false if none.
pub fn activate_focused(s: &mut State, tx: &mut Tx) -> bool {
    s.focus.reconcile(tx);
    let Some(key) = s.focus.origin(tx) else {
        // Nothing focused: make the first candidate focusable instead of doing nothing.
        read_elements_on_screen(s, tx, |s: &mut State, elements, tx| {
            s.focus.store(&s.screen, elements);
            if let Some(key) = s.focus.first(!modal_open(s)) {
                land(s, tx, key);
            }
        });
        return false;
    };

    // One focus model: the product key is the truth. Make Rune focus it in this same change so
    // the synthetic press below is routed to the control the ring is on, even when Rune's focus
    // still lagged (Rune resolves a `Tx::focus` before the queued key).
    if tx.focused() != Some(key.as_str()) {
        s.focus.current = Some(key.clone());
        s.focus.asked_in = s.focus.commits.get();
        tx.focus(key, true);
    } else {
        s.focus.current = Some(key);
    }
    // Return commits a text field; Space presses any other focused control (Rune's rule).
    let key = if tx.text_focused() {
        Key::Enter
    } else {
        Key::Text(" ".to_owned())
    };
    s.focus.activation_echo = Some(key.clone());
    #[cfg(test)]
    {
        s.focus.activations += 1;
    }
    tx.send_key(KeyEvent {
        key,
        mods: Mods::default(),
    });
    true
}

/// Keep a valid focus: restore the remembered key on this screen, else focus its first
/// candidate. `input` calls it when the gamepad becomes the active device.
pub fn recover(s: &mut State, tx: &mut Tx) {
    if tx.focused().is_some() {
        return;
    }
    restore_or_first(s, tx);
}

/// Page the scroll viewport nearest the focused element, by most of a viewport, as PageUp /
/// PageDown do. Returns false when nothing is focused, i.e. there is nothing to scroll around.
pub fn page(s: &mut State, tx: &mut Tx, pages: i32) -> bool {
    if pages == 0 {
        return false;
    }
    let Some(key) = tx
        .focused()
        .map(str::to_owned)
        .or_else(|| s.focus.current.clone())
    else {
        return false;
    };
    tx.scroll_page(key, pages.signum());
    true
}

/// Hover focus: a moving mouse focuses the focusable element under it, so every input shares one
/// focus state. Deliberately unlike [`land`]: a hover never scrolls ("moving content under the
/// cursor would fight the mouse") and never reacts to touch or to a move with a button held, so
/// taps, drags and touch pans cannot steal focus.
pub fn hover_at(s: &mut State, tx: &mut Tx, p: &rune::PointerEvent) {
    if p.touch() || p.pressing {
        return;
    }
    focus_under(s, tx, p.window_x, p.window_y, Under::Hover);
}

/// A pointer or touch press anywhere (the root and every dialog panel forward theirs here): the
/// control under it becomes the shared focus, so the next arrow press resumes from the card the
/// user clicked or tapped and the views style it.
///
/// Rune focuses a control on press by itself, but a mouse press hides the ring, so the control
/// under the mouse would lose the look hovering had just given it: a mouse press lands the same
/// focus hover does. A tap keeps Rune's rule (no ring after a tap) and is only mirrored.
pub fn pointer_pressed(s: &mut State, tx: &mut Tx, p: &rune::PointerEvent) {
    let touch = p.touch() || tx.touch_tap();
    focus_under(s, tx, p.window_x, p.window_y, Under::Press { touch });
}

/// Why [`focus_under`] is picking the control under the pointer.
#[derive(Clone, Copy)]
enum Under {
    Hover,
    Press { touch: bool },
}

/// Pick the control under window point (`x`, `y`) and give it the focus: with its ring for the
/// mouse, mirrored only for a tap.
fn focus_under(s: &mut State, tx: &mut Tx, x: f32, y: f32, why: Under) {
    // Controls not built on `ui::interactive` are recognised from the snapshot. Reads run in the
    // order they are asked, so this one is stored before the pick below resolves.
    if !s.focus.snapped {
        refresh(s, tx);
    }
    // Settle our own focus request against Rune's commit before comparing with it.
    s.focus.reconcile(tx);
    // What Rune shows right now. The pick below runs deferred, with a `Tx` that does not carry
    // the realized focus, so the comparison is taken here.
    let shown = tx
        .focus_visible()
        .then(|| tx.focused().map(str::to_owned))
        .flatten();
    // Hit-test the frame the user is looking at, not the focus snapshot. The snapshot is only
    // refreshed when a structural box moves or resizes, so it misses controls a build adds or
    // enables in the same rects: a library replacing its loading skeleton (placeholders and cards
    // share one rect), or a dialog re-enabling its buttons. A point pick is cheap: Rune keeps the
    // frame's hit index, and nothing is read while the mouse is still.
    tx.element_at_with(
        x,
        y,
        rune::Pick::new().interactive(true),
        move |s: &mut State, picked, tx| {
            let Some(picked) = picked else {
                return;
            };
            let key = match picked.data::<crate::ui::interactive::FocusTarget>() {
                Some(target) if target.enabled => target.key.clone(),
                // A disabled control: hovering it changes nothing.
                Some(_) => return,
                // Not built on the shared primitive (scene and test focusables): the snapshot
                // says whether it is a focus target. A gap between controls picks their
                // container, which is none, and keeps the current focus.
                None => {
                    let Some(key) = picked.key().map(str::to_owned) else {
                        return;
                    };
                    if !s.focus.has(&key, !modal_open(s)) {
                        return;
                    }
                    key
                }
            };
            match why {
                Under::Hover => hover_land(s, tx, key, shown.as_deref()),
                Under::Press { touch: true } => s.focus.mirror(key),
                // A press always lands, even on a control this module asked for a moment ago:
                // Rune's own press focus would otherwise drop that ask's ring.
                Under::Press { touch: false } => {
                    if shown.as_deref() == Some(key.as_str()) {
                        s.focus.mirror(key);
                    } else {
                        land_at(s, tx, key, false);
                    }
                }
            }
        },
    );
}

/// Focus the hovered control `key` without scrolling, unless it already shows focus. `shown` is
/// the control Rune drew the focus ring on when the pointer moved.
fn hover_land(s: &mut State, tx: &mut Tx, key: String, shown: Option<&str>) {
    // Compare with the focus Rune actually shows, not the product's last-known key. A press on
    // the background blurs Rune's focus and a pointer press hides its ring, while `current` still
    // names the control (so the next arrow resumes from it): deduping against `current` would
    // make hovering that control again a no-op. A request this module made and Rune has not
    // committed yet counts as shown.
    let asked = s.focus.pending.key() == Some(key.as_str());
    if shown != Some(key.as_str()) && !asked {
        land_at(s, tx, key, false);
    }
}

/// The screen just changed ([`crate::screens::navigate`]): the screen-entry focus policy.
///
/// With a control remembered on this screen (Back), focus returns to it right now, not a frame
/// later: the next key (Back, then Right x3 in one burst) continues from the control the user
/// came from, and `focus_when_shown` gives Rune the focused control and its ring as soon as the
/// screen that owns it is on screen, even when the grid is still loading when Back arrives. With
/// nothing remembered the screen owes its entry focus, placed by [`resolve_entry`] once the
/// screen has laid out.
pub fn screen_entered(s: &mut State, tx: &mut Tx) {
    s.focus.invalidate();
    match s.focus.remembered.get(&s.screen).cloned() {
        Some(key) => {
            s.focus.entry = Entry::Placed;
            s.focus.set_pending(key.clone(), true);
            tx.focus_when_shown(key, true);
        }
        None => s.focus.entry = Entry::Owed,
    }
}

/// Place the current screen's entry focus if it is still owed: a scene's seed, else the screen's
/// entry control (`entry_key`), else its first candidate standing in until [`entry_ready`]. The
/// screen's first laid-out frame calls this (the shell's content wrapper, which every routed
/// screen lays out in): navigation happens before the new elements have rects.
pub fn resolve_entry(s: &mut State, tx: &mut Tx, entry_key: fn(&State) -> Option<String>) {
    let key = match &s.focus.entry {
        Entry::Fallback | Entry::Placed => return,
        #[cfg(any(test, feature = "dev-scenes"))]
        Entry::Seeded(key) => Some(key.clone()),
        Entry::Owed => entry_key(s),
    };
    match key {
        Some(key) => {
            s.focus.entry = Entry::Placed;
            focus_key(s, tx, key);
        }
        None => {
            s.focus.entry = Entry::Fallback;
            restore_or_first(s, tx);
        }
    }
}

/// The current screen's entry control `key` has just laid out (its data landed after the first
/// frame): it takes over from the first candidate that stood in for it. Focus the user or a
/// scene already placed is left alone.
pub fn entry_ready(s: &mut State, tx: &mut Tx, key: String) {
    if matches!(s.focus.entry, Entry::Owed | Entry::Fallback) {
        s.focus.entry = Entry::Placed;
        focus_key(s, tx, key);
    }
}

/// Wolf data landed (`api::commit`). While the current screen's first candidate is standing in
/// for an entry control that was still loading, the entry control takes over as soon as this
/// data builds it (`entry`: the screen's [`crate::screens::entry_focus`]). Every screen gets
/// this from the one place data lands, so a screen whose sections load into placeholder rows of
/// the same size (Settings) does not need a layout change to hand focus over.
pub fn data_landed(s: &mut State, tx: &mut Tx, entry: fn(&State) -> Option<String>) {
    if s.focus.entry != Entry::Fallback {
        return;
    }
    if let Some(key) = entry(s) {
        s.focus.entry = Entry::Placed;
        request_when_shown(s, tx, key);
    }
}

/// Focus goes back to `key` without an ask: a closing dialog's modal layer hands Rune's focus
/// back to the control that opened it, and the rest of the app sees it at once.
///
/// The opener can be gone by then (the lobby it stood for stopped, the pair request it opened
/// was used up): Rune's modal layer then returns focus to nothing. Once the close has committed,
/// focus that did not land goes to the live control nearest `was` (where the opener was drawn,
/// [`rect_of`] when the dialog opened), else the screen's entry control, else its first
/// candidate. Never a dead key.
pub fn returned_to(s: &mut State, tx: &mut Tx, key: String, was: Option<[f32; 4]>) {
    s.focus.mirror(key);
    after_commit(s, tx, move |s, elements, tx| {
        s.focus.store(&s.screen, elements);
        let landed = elements.iter().any(|e| e.focused);
        if landed || matches!(s.focus.pending, PendingFocus::WhenShown(_)) {
            // Rune returned focus (or a claim made since is waiting for its control).
            return;
        }
        let allow_inert = !modal_open(s);
        let live = |key: &String| s.focus.has(key, allow_inert);
        let target = s
            .focus
            .current
            .clone()
            .filter(live)
            .or_else(|| was.and_then(|rect| nearest_to(&s.focus.items, rect, allow_inert)))
            .or_else(|| crate::screens::entry_focus(s).filter(live))
            .or_else(|| s.focus.first(allow_inert));
        if let Some(key) = target {
            land(s, tx, key);
        }
    });
}

/// Where `key` was drawn in the last snapshot. A dialog notes its opener's place when it opens:
/// behind an open modal Rune reports no focusable controls, so the place is not known later.
pub fn rect_of(s: &State, key: &str) -> Option<[f32; 4]> {
    s.focus
        .items
        .iter()
        .find(|item| item.key == key)
        .map(|item| item.rect)
}

/// Something placed the current screen's focus on purpose (a library landing, a dialog opening),
/// so no entry focus is owed any more.
pub fn entry_placed(s: &mut State) {
    s.focus.entry = Entry::Placed;
}

/// Whether the current screen's first laid-out frame has placed its entry focus (or its stand-in).
#[cfg(any(test, feature = "dev-scenes"))]
pub fn entry_settled(s: &State) -> bool {
    matches!(s.focus.entry, Entry::Fallback | Entry::Placed)
}

/// Restore the control remembered on this screen, else focus its first candidate.
///
/// Also a snapshot boundary: the first candidate needs this screen's laid-out frame, so the
/// geometry is read again rather than resolved from rects that may belong to the screen before.
fn restore_or_first(s: &mut State, tx: &mut Tx) {
    s.focus.invalidate();
    if let Some(key) = s.focus.remembered.get(&s.screen).cloned() {
        s.focus.set_pending(key.clone(), true);
        tx.focus_when_shown(key, true);
        return;
    }
    read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
        // A specific control can claim focus while the screen is still drawing: a library that
        // lands before its first frame calls `focus_after_load`, whose `focus_when_shown` Rune
        // keeps until the card mounts. The loading screen's first candidate (the header Back
        // button) is only the fallback for a screen that has no such claim; landing it here
        // replaces the ask and leaves focus on Back.
        let claimed = matches!(s.focus.pending, PendingFocus::WhenShown(_));
        s.focus.store(&s.screen, elements);
        if claimed {
            return;
        }
        let allow_inert = !modal_open(s);
        match s.focus.first(allow_inert) {
            Some(key) => land(s, tx, key),
            None => s.focus.current = None,
        }
    });
}

/// The library changed under the current focus and has nothing better to offer: restore the
/// remembered control or the screen's first candidate.
pub fn refocus_screen(s: &mut State, tx: &mut Tx) {
    restore_or_first(s, tx);
}

/// Drop the cached element geometry because the screen is changing. [`crate::screens::navigate`]
/// calls it the moment it switches, so a direction that arrives before the new screen's layout
/// can never resolve against the previous screen's rects. A pending ask belongs to the screen
/// being left and is dropped too: the new screen's entry focus claims focus.
pub fn invalidate_snapshot(s: &mut State) {
    s.focus.invalidate();
    s.focus.pending = PendingFocus::None;
}

/// Remember `key` as the focus to restore when the current screen is shown again, without moving
/// focus and without touching the snapshot.
///
/// [`crate::screens::navigate`] records where focus actually is on the screen it is leaving: Rune
/// can have focus a pointer-clicked card without going through [`land`]. Doing it synchronously
/// matters — a snapshot read is deferred, and by the time that read runs the screen has already
/// changed, so the outgoing card would be remembered under the *new* screen's slot.
pub fn remember(s: &mut State, key: impl Into<String>) {
    s.focus.remembered.insert(s.screen.clone(), key.into());
}

/// Forget the remembered focus for the current screen.
///
/// A route that remounts on every visit (the apps library, settings) focuses its entry control
/// again on each mount. Without this [`screen_entered`] would put focus back on the last control
/// of the previous visit.
pub fn forget_screen(s: &mut State) {
    s.focus.remembered.remove(&s.screen);
}

/// Focus `key` explicitly (autofocus, a dialog opener, a list restoring its own row).
/// Falls back to the host's first candidate when the key is not shown.
pub fn focus_key(s: &mut State, tx: &mut Tx, key: impl Into<String>) {
    let key = key.into();
    if s.focus.fresh() && s.focus.has(&key, !modal_open(s)) {
        land(s, tx, key);
        return;
    }
    read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
        s.focus.store(&s.screen, elements);
        let allow_inert = !modal_open(s);
        if s.focus.has(&key, allow_inert) {
            land(s, tx, key);
        } else if let Some(key) = s.focus.first(allow_inert) {
            land(s, tx, key);
        }
    });
}

/// Move the product focus to `key` and ask Rune for it after this change's layout, for a control
/// this change itself builds (a dialog step replacing the action list). Unlike [`focus_key`],
/// this never reads the snapshot: it describes the layout *before* the change, and falling back
/// inside it is how a step press lands on the old control. Remembered screen focus is left alone:
/// a dialog control is not where Back should return on this screen.
pub fn request(s: &mut State, tx: &mut Tx, key: impl Into<String>) {
    let key = key.into();
    s.focus.set_pending(key.clone(), false);
    tx.focus(key, true);
}

/// [`request`] for a control that mounts a change later (a library that arrives after the route
/// drew its skeleton). Rune keeps the ask until an element with this key shows, then focuses it,
/// so the first card takes focus when the data lands instead of the header staying focused.
pub fn request_when_shown(s: &mut State, tx: &mut Tx, key: impl Into<String>) {
    let key = key.into();
    s.focus.set_pending(key.clone(), true);
    tx.focus_when_shown(key, true);
}

/// Move focus to `key` after a change that re-orders keyed controls without moving any box (a
/// card grid being sorted). Returns nothing: the screen brings the view back to its own anchor
/// (the grid asks for offset 0).
///
/// [`focus_key`] would reveal `key` from the snapshot taken *before* the re-order, which still
/// describes where that control sat in the old order, so its scroll glide would travel to the
/// card's old position (typically the bottom of the list). This asks for the focus without any
/// reveal; the re-order's commit retires the old snapshot, so the next arrow reads the new order.
pub fn request_after_reorder(s: &mut State, tx: &mut Tx, key: impl Into<String>) {
    request_when_shown(s, tx, key);
}

/// Run `f` with the elements of the frame this change commits, once it is on screen.
/// `Tx::read_elements` runs before this change's view commit, so a read taken now still
/// describes the layout being replaced, and a read queued *from* a read waits for the next frame
/// (`Tx::read_elements` document). A change applied outside a frame (`AppHandle::update`: a
/// gamepad press, a Wolf reply) commits on the next frame, after that frame's reads, so the read
/// is queued again until a view commit has happened since the ask: a few frames at most, and
/// none once `f` has run.
fn after_commit(
    s: &State,
    tx: &mut Tx,
    f: impl FnOnce(&mut State, &[ElementInfo], &mut Tx) + 'static,
) {
    /// Frames to wait for the commit. A change that commits nothing has nothing to wait for.
    const FRAMES: u8 = 4;
    let asked = s.focus.commits.get();
    when_committed(s, tx, asked, FRAMES, Box::new(f));
}

type ElementsFn = Box<dyn FnOnce(&mut State, &[ElementInfo], &mut Tx)>;

fn when_committed(s: &State, tx: &mut Tx, asked: u64, frames: u8, f: ElementsFn) {
    read_elements_on_screen(s, tx, move |s, elements, tx| {
        if s.focus.commits.get() != asked {
            f(s, elements, tx);
        } else if let Some(frames) = frames.checked_sub(1) {
            when_committed(s, tx, asked, frames, f);
        }
    });
}

/// The 4 pt lift a focused card takes. Views add it with `El::offset(0.0, focus_lift(s, key))`,
/// animated on the element's `motion::LIFT` spring.
pub fn focus_lift(s: &State, key: &str) -> f32 {
    if s.focus.current() == Some(key) {
        -4.0
    } else {
        0.0
    }
}

/// Ask for a fresh snapshot without moving focus, so [`FocusState::current`] catches up with
/// focus this module did not move: Rune focuses a focusable element on pointer press, and Tab
/// traversal is Rune's own too. Cheap: one deferred element read, only on the input that needs
/// it, never per frame.
#[cfg(any(test, feature = "dev-scenes"))]
pub fn refresh_snapshot(tx: &mut Tx) {
    // Unscoped by design: Tab traversal is Rune's own and the debug scene that uses this never
    // switches screens mid-change. Product screens refresh through `refresh_on_layout`.
    tx.read_elements(|s: &mut State, elements, _tx| s.focus.store(&s.screen, elements));
}

/// `El::on_layout_tx` observer for a structural node (the shell's content wrapper, a dialog, a
/// screen root): keep the snapshot equal to the layout now on screen. Layout observers fire only
/// when the box actually moves or resizes, so an idle screen costs nothing, and the first arrow
/// press after a screen switch, dialog open or data load resolves from current geometry instead of
/// refreshing lazily and coming back empty.
pub fn refresh_on_layout(s: &mut State, _rect: [f32; 4], tx: &mut Tx) {
    refresh(s, tx);
}

fn land(s: &mut State, tx: &mut Tx, key: String) {
    land_at(s, tx, key, true);
}

/// [`land`] with the reveal step optional: hover focus moves the same focus state without
/// scrolling.
fn land_at(s: &mut State, tx: &mut Tx, key: String, reveal: bool) {
    if s.focus.remembered.get(&s.screen) != Some(&key) {
        s.focus.remembered.insert(s.screen.clone(), key.clone());
    }
    s.focus.set_pending(key.clone(), false);
    tx.focus(key.clone(), true);
    if reveal {
        // Reveal the focused element on a 220 ms ease-out, just far enough, cancelling any glide
        // still running (a request to where it already is stops it). `pre_jump(false)` keeps a
        // long first reveal travelling from the top instead of cutting two viewports ahead, which
        // would be a visible jump.
        match s
            .focus
            .items
            .iter()
            .find(|item| item.key == key)
            .and_then(|item| item.scroll.clone())
        {
            Some(target) => tx.scroll_to_glide(
                target.viewport,
                target.offset[0],
                target.offset[1],
                ScrollGlide::new().spring(motion::SCROLL).pre_jump(false),
            ),
            // No snapshot detail for this key: let Rune reveal it with its own nearest rule.
            None => tx.scroll_into_view(key),
        }
    }
}

/// Declare the padding a scroll viewport keeps between a revealed element and its edge.
/// Screens call this from their first-layout hook (or `on_enter`) with the value their viewport
/// uses; unregistered viewports scroll flush.
pub fn set_scroll_margin(s: &mut State, viewport: impl Into<String>, margin: f32) {
    s.focus
        .scroll_margins
        .insert(viewport.into(), margin.max(0.0));
}

// --- Scroll reveal: nearest placement. ---

/// The nearest scroll viewport ancestor of `elements[index]`, and the offsets it needs to
/// reveal that element. `None` when there is no scroll viewport or nothing to reveal.
///
/// Rects and `scrolled` are presented values, so the content position (`rect + scrolled`) is
/// stable while a glide runs. That is what lets key repeat retarget from the frame on screen
/// without jitter: each press asks from the element's own place, not from a stale offset.
fn reveal_target(
    elements: &[ElementInfo],
    by_path: &HashMap<&str, usize>,
    element: &ElementInfo,
    margins: &HashMap<String, f32>,
) -> Option<ScrollTarget> {
    let mut path = element.path.as_str();
    let viewport = loop {
        path = path.rsplit_once('/')?.0;
        let node = elements.get(*by_path.get(path)?)?;
        if node.scroll_axes[0] || node.scroll_axes[1] {
            break node;
        }
    };
    let viewport_key = viewport
        .key
        .clone()
        .unwrap_or_else(|| viewport.path.clone());
    let margin = margins.get(&viewport_key).copied().unwrap_or(0.0);

    let mut offset = [0.0; 2];
    for axis in 0..2 {
        let current = element.scrolled[axis] - viewport.scrolled[axis];
        offset[axis] = current;
        if !viewport.scroll_axes[axis] {
            continue;
        }
        let content = (element.rect[axis] + element.scrolled[axis])
            - (viewport.rect[axis] + viewport.scrolled[axis]);
        let extent = element.rect[axis + 2];
        let viewport_extent = viewport.rect[axis + 2];
        // A card that cannot fit the padded band keeps as much padding as fits, so a tall
        // focused card still shows whole instead of losing its top to the padding.
        let margin = margin.min(((viewport_extent - extent).max(0.0)) / 2.0);
        offset[axis] = reveal_offset(current, content, extent, viewport_extent, margin);
    }
    Some(ScrollTarget {
        viewport: viewport_key,
        offset,
    })
}

/// Nearest placement (already-visible and taller-than-viewport elements stay put; otherwise
/// align to the edge the element crossed, with the viewport's padding). Rune clamps to the
/// content's ends.
fn reveal_offset(current: f32, top: f32, size: f32, viewport: f32, margin: f32) -> f32 {
    let margin = margin.max(0.0);
    let start = current + margin;
    let end = current + viewport - margin;
    let bottom = top + size;
    if top >= start && bottom <= end {
        return current;
    }
    if top <= start && bottom >= end {
        return current;
    }
    if top < start {
        top - margin
    } else {
        bottom - viewport + margin
    }
}

fn refresh(s: &State, tx: &mut Tx) {
    read_elements_on_screen(s, tx, |s: &mut State, elements, _tx| {
        s.focus.store(&s.screen, elements)
    });
}

/// `Tx::read_elements` scoped to the screen that asked for it. The read is deferred until after
/// the handler that asked, and that handler may itself have changed `State::screen` (navigate,
/// Back). The elements on screen then belong to a different screen, so the callback is dropped
/// instead of resolving focus against controls the user has already left.
fn read_elements_on_screen(
    s: &State,
    tx: &mut Tx,
    f: impl FnOnce(&mut State, &[ElementInfo], &mut Tx) + 'static,
) {
    let screen = s.screen.clone();
    tx.read_elements(move |s: &mut State, elements, tx| {
        if s.screen == screen {
            f(s, elements, tx);
        }
    });
}

/// Whether a modal layer owns input right now. The snapshot keeps the geometry of the screen
/// underneath (it did not move), and those items are candidates again the moment the dialog
/// closes, even if the next commit has not rebuilt them without the inert flag yet.
fn modal_open(s: &State) -> bool {
    #[cfg(any(test, feature = "dev-scenes"))]
    if crate::dev::modal_open(s) {
        return true;
    }
    s.dialogs.open.is_some()
}

/// The element path of `screen`'s content wrapper (`shell/content/...`) in this element listing.
/// Every product route draws its body inside that keyed wrapper, so its path identifies which
/// screen a layout read's body controls belong to.
fn content_path<'a>(screen: &Screen, elements: &'a [ElementInfo]) -> Option<&'a str> {
    let content = crate::shell::content_key(screen);
    elements
        .iter()
        .find(|element| element.key.as_deref() == Some(content.as_str()))
        .map(|element| element.path.as_str())
}

/// Whether `path` is `root` or one of its descendants (element paths are `/`-joined).
fn within_path(path: &str, root: &str) -> bool {
    path == root
        || (path.len() > root.len()
            && path.starts_with(root)
            && path.as_bytes()[root.len()] == b'/')
}

// --- Geometry: direction scoring and the fallback pass. ---

fn center(rect: [f32; 4]) -> (f32, f32) {
    (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5)
}

/// Whether the spans `[a, a + a_len]` and `[b, b + b_len]` share more than a point.
fn spans_overlap(a: f32, a_len: f32, b: f32, b_len: f32) -> bool {
    a < b + b_len && b < a + a_len
}

/// Centre-to-centre travel, except that a candidate sharing the origin's span across the
/// direction of travel counts as straight ahead (no sideways drift). Without that, a wide row's
/// centre sits far from a small control above it, so Down from the header Back button would skip
/// the first full-width settings row for the second (its centre is closer to the 60° cone), and
/// Up from a row would prefer the header over a control right above it.
fn direction_delta(dir: NavDirection, current: [f32; 4], cand: [f32; 4]) -> Option<(f32, f32)> {
    let (cx, cy) = center(current);
    let (nx, ny) = center(cand);
    let mut dx = nx - cx;
    let mut dy = ny - cy;
    match dir {
        NavDirection::Up | NavDirection::Down
            if spans_overlap(current[0], current[2], cand[0], cand[2]) =>
        {
            dx = 0.0;
        }
        NavDirection::Left | NavDirection::Right
            if spans_overlap(current[1], current[3], cand[1], cand[3]) =>
        {
            dy = 0.0;
        }
        _ => {}
    }
    let min_h = current[2].min(cand[2]) * 0.25;
    let min_v = current[3].min(cand[3]) * 0.25;
    let ahead = match dir {
        NavDirection::Left => dx < -min_h,
        NavDirection::Right => dx > min_h,
        NavDirection::Up => dy < -min_v,
        NavDirection::Down => dy > min_v,
    };
    ahead.then_some((dx, dy))
}

fn within_angle(dir: NavDirection, dx: f32, dy: f32, max_angle: f32) -> bool {
    let (ux, uy) = match dir {
        NavDirection::Left => (-1.0, 0.0),
        NavDirection::Right => (1.0, 0.0),
        NavDirection::Up => (0.0, -1.0),
        NavDirection::Down => (0.0, 1.0),
    };
    let len = dx.hypot(dy);
    if len <= f32::EPSILON {
        return false;
    }
    let cosine = ((dx * ux + dy * uy) / len).clamp(-1.0, 1.0);
    cosine.acos() <= max_angle
}

fn direction_score(
    dir: NavDirection,
    current: [f32; 4],
    cand: [f32; 4],
    max_angle: f32,
) -> Option<f32> {
    let (dx, dy) = direction_delta(dir, current, cand)?;
    if !within_angle(dir, dx, dy, max_angle) {
        return None;
    }
    Some(match dir {
        NavDirection::Left | NavDirection::Right => dx.abs() + dy.abs() * 2.0,
        NavDirection::Up | NavDirection::Down => dy.abs() + dx.abs() * 2.0,
    })
}

/// The live candidate whose centre is nearest the centre of `rect` (where a control that is gone
/// used to be).
fn nearest_to(items: &[FocusItem], rect: [f32; 4], allow_inert: bool) -> Option<String> {
    let (x, y) = center(rect);
    items
        .iter()
        .filter(|item| !item.inert || allow_inert)
        .map(|item| {
            let (cx, cy) = center(item.rect);
            ((cx - x).hypot(cy - y), item)
        })
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .map(|(_, item)| item.key.clone())
}

/// Best candidate key in `dir` from `origin`, or `None` at an edge.
///
/// The origin's own [`Area`] is searched first, so a header control's neighbour in the header
/// row wins over a nearer card below it. Only an area with nothing in the 60° cone hands the move
/// to the next area that way, searched with the 85° cone (the old app's region fallback). When
/// that finds nothing too (there is no area below the body, nor beside a dialog), the 85° cone
/// searches the origin's own area last, so Down from the end of a full row still reaches a short
/// row below.
fn nearest<'a>(
    items: &'a [FocusItem],
    origin: &str,
    dir: NavDirection,
    allow_inert: bool,
) -> Option<&'a str> {
    let from = items.iter().find(|i| i.key == origin)?;
    let origin_rect = from.rect;
    let pick = |area: Area, max_angle: f32| {
        let mut best: Option<(f32, f32, &str)> = None;
        for item in items {
            if item.key == origin || item.area != area || (item.inert && !allow_inert) {
                continue;
            }
            let Some(score) = direction_score(dir, origin_rect, item.rect, max_angle) else {
                continue;
            };
            let drift = center_drift(dir, origin_rect, item.rect);
            if best.is_none_or(|(b, b_drift, _)| better(score, drift, b, b_drift)) {
                best = Some((score, drift, item.key.as_str()));
            }
        }
        best
    };
    pick(from.area, MAX_NAVIGATION_ANGLE)
        .or_else(|| {
            let next = from.area.next(dir)?;
            pick(next, MAX_REGION_FALLBACK_ANGLE)
        })
        .or_else(|| pick(from.area, MAX_REGION_FALLBACK_ANGLE))
        .map(|(_, _, key)| key)
}

/// Half a point: scores and drifts closer than this are the same distance on screen.
const TIE: f32 = 0.5;

/// Whether a candidate at (`score`, `drift`) beats the best so far, visited in tree order.
///
/// The lower score wins. Two controls that both count as straight ahead (they share the
/// origin's span, [`direction_delta`]) score the same, and the one whose centre lines up better
/// wins: Up from a keypad's Cancel reaches the key above it, not the one beside that. A control
/// centred over a pair (a keypad's middle key over Cancel | Pair) is a true tie, and the later
/// control in reading order wins: a dialog's footer reads secondary then primary, so Down from
/// the last digit continues to the dialog's action.
fn better(score: f32, drift: f32, best: f32, best_drift: f32) -> bool {
    if (score - best).abs() > TIE {
        score < best
    } else if (drift - best_drift).abs() > TIE {
        drift < best_drift
    } else {
        true
    }
}

/// How far `cand`'s centre sits off `current`'s, across the direction of travel.
fn center_drift(dir: NavDirection, current: [f32; 4], cand: [f32; 4]) -> f32 {
    let (cx, cy) = center(current);
    let (nx, ny) = center(cand);
    match dir {
        NavDirection::Up | NavDirection::Down => (nx - cx).abs(),
        NavDirection::Left | NavDirection::Right => (ny - cy).abs(),
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wiring_tests;
