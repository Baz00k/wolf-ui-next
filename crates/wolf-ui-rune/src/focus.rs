//! The ONE focus system: spatial (2D) navigation between focusable elements for gamepad,
//! arrow keys and remote. OWNER: focus agent. Signatures below are a contract — keep them.
//!
//! # How this ports `crates/wolf-ui/assets/focus-navigation.js`
//!
//! The Dioxus app runs ~520 lines of browser JS for this. The rules that matter, ported here:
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
//!   so the visually nearest card in the row below wins over the next index. With no candidate
//!   in that cone, a second 85° pass connects explicitly ordered areas (JS region fallback).
//! * Focus is trapped in an open dialog. Rune does the trapping for us: `El::modal(true, ..)`
//!   makes everything outside the dialog `inert`, and inert elements are not candidates while a
//!   modal is open.
//! * Arrow movement is geometric, so crossing out of an area (header → grid) lands on the
//!   nearest element in the new area, exactly as the JS region fallback does.
//!
//! Deliberate simplification: the JS engine also keeps a `data-focus-scope` per area (search
//! inside the current scope first, then ordered regions). We search every non-inert focusable
//! element by geometry instead. The observable behaviour the product needs — nearest neighbour
//! in the direction, no wrapping at an edge, trapped in modals — is the same, and it needs no
//! extra markup contract from the screen owners. Nested scopes can be added later by tagging
//! keys.
//!
//! # Rune API notes (verified against the pinned rev)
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
//!   rect, and the offset its nearest scroll viewport needs, refreshed on each focus action and
//!   by `on_layout` observers on the shell content, dialogs and screen roots) and does the
//!   neighbour search synchronously. Layout observers fire only when a box moves or resizes, so
//!   nothing runs per frame and idle cost is zero; a screen switch, dialog open or data load is
//!   already in the snapshot before the next press instead of being refreshed lazily by it.
//! * `Tx::scroll_to_glide(viewport, x, y, ScrollGlide::new().spring(motion::SCROLL).pre_jump(false))`
//!   animates the reveal. Rune's own `scroll_into_view` computes the same nearest placement but
//!   lands at once, so the snapshot precomputes the JS target and glides it on a 220 ms
//!   zero-bounce spring (Dioxus: `easeOutCubic`, 220 ms). A repeat keeps the glide's speed while
//!   it retargets, so holding a direction travels continuously instead of stepping.
//!   [`page`] is the engine's `scrollPage` for PageUp / PageDown, and [`hover_at`] is its
//!   `pointermove` hover focus (no scroll, never for touch or a held drag).
//! * `Tx::send_key(KeyEvent)` delivers a key as if typed, routed through focus and the element's
//!   `on_press`. Rune presses a focused control on Space (`Key::Text(" ")`), or Return for
//!   text fields, so `activate_focused` synthesises that key rather than reaching into handlers
//!   (which have no public "press" entry point). The key comes back through `App::on_key_capture`
//!   once; [`FocusState::take_activation_echo`] recognises it so it is never dispatched twice.
//!   Identity, not a frame-time window: two real presses before the next frame both count.

use std::collections::HashMap;

use rune::{
    Color, Cx, El, ElementInfo, Key, KeyEvent, Mods, ScrollGlide, ScrollSpec, TextStyle, Tx, col,
    el, row, text,
};

use crate::state::{Screen, State};
use crate::theme::motion;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NavDirection {
    Up,
    Down,
    Left,
    Right,
}

/// JS `MAX_NAVIGATION_ANGLE_RADIANS = 60°`.
const MAX_NAVIGATION_ANGLE: f32 = std::f32::consts::FRAC_PI_3;
/// JS `MAX_REGION_FALLBACK_ANGLE_RADIANS = 85°`.
const MAX_REGION_FALLBACK_ANGLE: f32 = 85.0 * std::f32::consts::PI / 180.0;

/// One focusable element as of the last snapshot: its authored key, drawn rect, and the
/// animated reveal (if any) its nearest scroll viewport needs for that rect.
#[derive(Debug, Clone)]
struct FocusItem {
    key: String,
    rect: [f32; 4],
    /// Rune reports `inert` for everything behind an open modal. Geometry is kept (the screen
    /// underneath does not move), but candidacy depends on the product's modal state at move
    /// time: the instant a dialog closes, its screen is reachable again even before the next
    /// commit clears the flag.
    inert: bool,
    scroll: Option<ScrollTarget>,
    /// The control's authored label. The footer shows it as the Confirm action hint, standing in
    /// for the Dioxus `data-actions` attribute.
    label: Option<String>,
}

/// One `scroll-animation.js` reveal: the viewport to glide, and where its offsets should end.
#[derive(Debug, Clone)]
struct ScrollTarget {
    /// Viewport key (or path when unkeyed), the handle `Tx::scroll_to_glide` takes.
    viewport: String,
    /// Target `[x, y]` offsets. Axes the viewport does not scroll are ignored by Rune.
    offset: [f32; 2],
}

#[derive(Default)]
pub struct FocusState {
    /// The last key focus moved to or was seen on: the ring the views draw.
    current: Option<String>,
    /// The key this module asked Rune to focus and has not yet seen focused. Rune resolves a
    /// `Tx::focus` at the next commit, so within one frame this is newer than `tx.focused()`.
    /// Cleared as soon as the realized focus matches it.
    pending: Option<String>,
    /// Whether `pending` was asked with `Tx::focus_when_shown`. Rune keeps such an ask through
    /// any number of commits until the element shows, so it is still the product's intent even
    /// when the screen's first laid-out frame only offers a placeholder (the loading header).
    /// A screen-change fallback must not replace it with its first candidate.
    pending_when_shown: bool,
    /// Last focused key per screen (`format!("{:?}", State::screen)`), so Back restores focus.
    remembered: HashMap<String, String>,
    /// Focusable rects from the last snapshot, in tree order.
    items: Vec<FocusItem>,
    /// Scroll padding per viewport key, declared by the screen (`Dioxus scroll-py-*`).
    scroll_margins: HashMap<String, f32>,
    /// Whether `items` reflects a finished layout (false before the first snapshot).
    snapped: bool,
    /// The key `activate_focused` synthesised, waiting for its one echo through
    /// `input::on_key_capture`. Consumed by key identity, so a real press arriving before the
    /// next frame is never mistaken for it (and a frozen animation clock cannot strand it).
    activation_echo: Option<Key>,
    /// Frame time of the last focus this module asked Rune for. A snapshot taken at or before
    /// it describes the frame *before* that focus, so it must not undo it.
    requested_at: f64,
    /// Whether the root has had a laid-out frame to focus from.
    booted: bool,
    /// Demo scene state for the `focus-grid` scene (owned here so no other file changes for it).
    pub demo: DemoState,
    /// How many synthetic activation keys this module has sent. A test seam: one physical
    /// Confirm must produce exactly one, on every screen and inside dialogs.
    #[cfg(test)]
    pub activations: u64,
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

    /// The authored label of `key` from the last element snapshot, when it is a current focusable.
    /// The footer uses it as the Confirm hint (Dioxus reads the same thing from `data-actions`).
    pub fn label_of(&self, key: &str) -> Option<&str> {
        self.items
            .iter()
            .find(|item| item.key == key)?
            .label
            .as_deref()
    }

    /// Record `key` as focused without a `Tx`. For scenes (there is no frame to focus from
    /// during scene setup) and tests; the interactive path is [`focus_key`].
    pub fn seed(&mut self, key: impl Into<String>) {
        self.current = Some(key.into());
        self.clear_pending();
    }

    /// Record the key this module is asking Rune for. `when_shown` asks through
    /// `Tx::focus_when_shown`, which survives commits until the element exists.
    fn set_pending(&mut self, key: String, when_shown: bool, now: f64) {
        self.current = Some(key.clone());
        self.pending = Some(key);
        self.pending_when_shown = when_shown;
        self.requested_at = now;
    }

    fn clear_pending(&mut self) {
        self.pending = None;
        self.pending_when_shown = false;
    }

    /// Settle a pending focus request against Rune. Within the change that asked, the ask is
    /// newer than `Tx::focused()` and stays the origin; once a commit has run (the frame clock
    /// moved past `requested_at`), Rune's realized focus is authoritative — it may be our key,
    /// or another control something else focused since.
    fn reconcile(&mut self, tx: &Tx) {
        let Some(pending) = self.pending.as_deref() else {
            return;
        };
        if tx.t() > self.requested_at + 1e-9 {
            if let Some(focused) = tx.focused()
                && self.current.as_deref() != Some(focused)
            {
                self.current = Some(focused.to_owned());
            }
            self.clear_pending();
        } else if Some(pending) == tx.focused() {
            self.clear_pending();
        }
    }

    /// The key focus should act from: a request still waiting for Rune's commit, else Rune's
    /// realized focus, else the last key this module saw.
    fn origin(&self, tx: &Tx) -> Option<String> {
        self.pending
            .clone()
            .or_else(|| tx.focused().map(str::to_owned))
            .or_else(|| self.current.clone())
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

    fn store(&mut self, screen: &Screen, elements: &[ElementInfo], now: f64) {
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
        if crate::shell::has_chrome(screen) && own_content.is_none() && !content_paths.is_empty() {
            return;
        }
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
            self.items.push(FocusItem {
                key: key.to_owned(),
                rect: e.rect,
                inert: e.inert,
                scroll: reveal_target(elements, &by_path, e, &self.scroll_margins),
                label: e.label.clone(),
            });
        }
        // Adopt focus Rune moved itself (pointer press, Tab traversal) — but a snapshot taken in
        // the same change as our own `tx.focus` still describes the frame before it, so it must
        // not undo the key this module just moved to. A `focus_when_shown` ask still owed is
        // also authoritative: Rune's fallback (the loading screen's header) is not the product's
        // focus, and adopting it would replace the card the ask is waiting for. It is adopted
        // once the ask itself lands.
        if now > self.requested_at + 1e-9
            && let Some(focused) = elements
                .iter()
                .find(|e| e.focused)
                .and_then(|e| e.key.as_deref())
            && (self.pending.as_deref() == Some(focused) || !self.pending_when_shown)
        {
            // The ask landed (or Rune focused something else instead): either way it is no
            // longer pending, and Rune's realized focus is the shared state's focus.
            self.clear_pending();
            if self.current.as_deref() != Some(focused) {
                self.current = Some(focused.to_owned());
            }
        }
        self.snapped = true;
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

    if let Some(origin) = origin {
        let allow_inert = !modal_open(s);
        if s.focus.snapped && s.focus.has(&origin, allow_inert) {
            let target = nearest(&s.focus.items, &origin, dir, allow_inert).map(str::to_owned);
            match target {
                Some(key) => {
                    land(s, tx, key);
                    refresh(s, tx);
                    return true;
                }
                None => {
                    refresh(s, tx);
                    return false;
                }
            }
        }
    }

    // No usable snapshot yet (first input after a rebuild, or focus is on a key that no longer
    // exists): resolve after this change's layout, then move in the same frame.
    read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
        s.focus.store(&s.screen, elements, tx.t());
        let allow_inert = !modal_open(s);
        let origin = s
            .focus
            .current
            .clone()
            .filter(|k| s.focus.has(k, allow_inert));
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
            s.focus.store(&s.screen, elements, tx.t());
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
        s.focus.requested_at = tx.t();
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

/// The JS engine's `ensureFocusableActiveElement`: keep a valid focus, otherwise restore the
/// remembered key on this screen or focus its first candidate. `input` calls it when the
/// gamepad becomes the active device, as the Dioxus `InputProvider` does on a source change.
pub fn recover(s: &mut State, tx: &mut Tx) {
    if tx.focused().is_some() {
        return;
    }
    on_screen_changed(s, tx);
}

/// Page the scroll viewport nearest the focused element, as PageUp / PageDown do in
/// `scroll-animation.js` (`scrollPage` scrolls the focused element's nearest scroller by most of
/// a viewport). Returns false when nothing is focused, i.e. there is nothing to scroll around.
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

/// Hover focus: the JS engine focuses the focusable element under a moving mouse so every input
/// shares one focus state (`pointermove` in `focus-navigation.js`). Deliberately unlike
/// [`land`]: a hover never scrolls ("moving content under the cursor would fight the mouse") and
/// never reacts to touch or to a move with a button held, so taps, drags and touch pans cannot
/// steal focus.
pub fn hover_at(s: &mut State, tx: &mut Tx, p: &rune::PointerEvent) {
    if p.touch() || p.pressing {
        return;
    }
    focus_under(s, tx, p.window_x, p.window_y);
}

/// A mouse press on a control: Rune focuses it on press but hides the ring (a pointer press is
/// not `:focus-visible`), so the control under the mouse lost the look hovering had just given
/// it. Show the same focus as hover does. Touch keeps Rune's rule (no ring after a tap).
pub fn press_at(s: &mut State, tx: &mut Tx, p: &rune::PointerEvent) {
    if p.touch() || tx.touch_tap() {
        return;
    }
    focus_under(s, tx, p.window_x, p.window_y);
}

/// Pick the control under window point (`x`, `y`) and give it the focus (with its ring).
fn focus_under(s: &mut State, tx: &mut Tx, x: f32, y: f32) {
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
    // enables in the same rects: a library replacing its loading skeleton (eight placeholders and
    // two rows of cards share one rect) left hover finding nothing until an arrow press refreshed
    // it, and a dialog re-enabling its buttons did the same. A point pick is cheap: Rune keeps the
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
            hover_land(s, tx, key, shown.as_deref());
        },
    );
}

/// Focus the hovered control `key` without scrolling, unless it already shows focus. `shown` is
/// the control Rune drew the focus ring on when the pointer moved.
fn hover_land(s: &mut State, tx: &mut Tx, key: String, shown: Option<&str>) {
    // Compare with the focus Rune actually shows, not the product's last-known key. A press on
    // the background blurs Rune's focus and a pointer press hides its ring, while `current` still
    // names the control (so the next arrow resumes from it); deduping against `current` made
    // hovering that control again a no-op, which is how the header Back button stayed unfocused
    // under the mouse. A request this module made and Rune has not committed yet counts as shown.
    let asked = s.focus.pending.as_deref() == Some(key.as_str());
    if shown != Some(key.as_str()) && !asked {
        land_at(s, tx, key, false);
    }
}

/// The innermost focusable whose rect holds the point (tree order, so the last hit wins).
fn hit(items: &[FocusItem], x: f32, y: f32, allow_inert: bool) -> Option<&str> {
    items
        .iter()
        .rev()
        .find(|item| {
            if item.inert && !allow_inert {
                return false;
            }
            let [rx, ry, rw, rh] = item.rect;
            x >= rx && x < rx + rw && y >= ry && y < ry + rh
        })
        .map(|item| item.key.as_str())
}

/// Call after changing `State::screen`: restores remembered focus or focuses the screen's default.
///
/// A screen change is also a snapshot boundary. Rune resolves a `Tx::focus` at the next commit,
/// so a gamepad burst can deliver the next direction before the new screen has rects; resolving
/// that direction from the previous screen's snapshot is how Back used to leave focus on the old
/// screen's card (or the header chrome) instead of the control the user came from.
pub fn on_screen_changed(s: &mut State, tx: &mut Tx) {
    s.focus.invalidate();
    let remembered = s.focus.remembered.get(&screen_id(&s.screen)).cloned();
    match remembered {
        Some(key) => {
            // Product focus is the truth and has to be right now, not a frame later: the next
            // key (Back, then Right x3 in one burst) continues from the control the user came
            // from. `focus_when_shown` gives Rune the focused control and its ring as soon as the
            // screen that owns it is on screen (Dioxus' autofocus on remount), even when the
            // grid is still loading when Back arrives.
            s.focus.set_pending(key.clone(), true, tx.t());
            tx.focus_when_shown(key, true);
        }
        // A screen with no remembered focus starts on its first candidate, which needs a
        // laid-out frame to know.
        None => read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
            // A specific control can claim focus while the screen is still drawing: a library
            // that lands before its first frame calls `focus_after_load`, whose
            // `focus_when_shown` Rune keeps until the card mounts. The loading screen's first
            // candidate (the header Back button) is only the fallback for a screen that has no
            // such claim; landing it here replaces the ask and leaves focus on Back.
            let claimed = s.focus.pending_when_shown;
            s.focus.store(&s.screen, elements, tx.t());
            if claimed {
                return;
            }
            let allow_inert = !modal_open(s);
            match s.focus.first(allow_inert) {
                Some(key) => land(s, tx, key),
                None => s.focus.current = None,
            }
        }),
    }
}

/// Drop the cached element geometry because the screen is changing. [`on_screen_changed`] does
/// this itself once the new screen lays out; [`crate::screens::navigate`] calls it the moment it
/// switches, so a direction that arrives before that layout can never resolve against the
/// previous screen's rects. A pending ask belongs to the screen being left and is dropped too:
/// the new screen's own boot/first candidate claims focus.
pub fn invalidate_snapshot(s: &mut State) {
    s.focus.invalidate();
    s.focus.clear_pending();
}

/// Whether the current screen has a remembered control to come back to. [`on_screen_changed`]
/// resolves that without reading any geometry, so `navigate` can do it in the change that switches
/// screens; a screen with no remembered focus needs its first laid-out frame to pick a candidate.
pub fn has_remembered(s: &State) -> bool {
    s.focus.remembered.contains_key(&screen_id(&s.screen))
}

/// Remember `key` as the focus to restore when the current screen is shown again, without moving
/// focus and without touching the snapshot.
///
/// [`crate::screens::navigate`] records where focus actually is on the screen it is leaving: Rune
/// can have focus a pointer-clicked card without going through [`land`]. Doing it synchronously
/// matters — a snapshot read is deferred, and by the time that read runs the screen has already
/// changed, so the outgoing card would be remembered under the *new* screen's slot.
pub fn remember(s: &mut State, key: impl Into<String>) {
    s.focus.remembered.insert(screen_id(&s.screen), key.into());
}

/// Forget the remembered focus for the current screen.
///
/// A route that remounts on every visit (the apps library) starts from its first card again in
/// Dioxus, because the card's `autofocus` prop runs on the new mount. Without this the focus
/// restore in [`on_screen_changed`] would put focus back on the last card of the previous visit.
pub fn forget_screen(s: &mut State) {
    s.focus.remembered.remove(&screen_id(&s.screen));
}

/// Focus `key` explicitly (autofocus, a dialog opener, a list restoring its own row).
/// Falls back to the host's first candidate when the key is not shown.
pub fn focus_key(s: &mut State, tx: &mut Tx, key: impl Into<String>) {
    let key = key.into();
    if s.focus.snapped && s.focus.has(&key, !modal_open(s)) {
        land(s, tx, key);
        return;
    }
    read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
        s.focus.store(&s.screen, elements, tx.t());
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
    s.focus.set_pending(key.clone(), false, tx.t());
    tx.focus(key, true);
}

/// [`request`] for a control that mounts a change later (a library that arrives after the route
/// drew its skeleton). Rune keeps the ask until an element with this key shows, then focuses it,
/// so the first card takes focus when the data lands instead of the header staying focused.
pub fn request_when_shown(s: &mut State, tx: &mut Tx, key: impl Into<String>) {
    let key = key.into();
    s.focus.set_pending(key.clone(), true, tx.t());
    tx.focus_when_shown(key, true);
}

/// Move focus to `key` after a change that re-ordered keyed controls without moving any box (a
/// card grid being sorted), and rebuild the geometry snapshot from the new order. Returns nothing:
/// the screen brings the view back to its own anchor (the grid asks for offset 0).
///
/// [`focus_key`] would reveal `key` from the snapshot taken *before* the re-order, which still
/// describes where that control sat in the old order. Worse, when the snapshot does not contain
/// `key` at all (a library that landed after the skeleton left the snapshot describing the
/// skeleton), `focus_key` defers the reveal until after the handler: its scroll glide is queued
/// after the screen's own `scroll_to_instant`, so the grid travels to the card's old position —
/// typically the bottom of the list. This asks for the focus without any reveal, drops the stale
/// rects, and reads the new order from the commit this change produces.
///
/// A keyed re-order moves no box, so no `on_layout` observer fires and the next arrow press would
/// otherwise move from the old order's geometry.
pub fn request_after_reorder(s: &mut State, tx: &mut Tx, key: impl Into<String>) {
    request_when_shown(s, tx, key);
    refresh_after_commit(s, tx);
}

/// Drop the current geometry and read it again on the next frame, once the change that asked has
/// committed and laid out. `Tx::read_elements` runs before this change's view commit, so a read
/// taken now still describes the layout being replaced; a read queued *from* a read is deferred to
/// the next frame (`Tx::read_elements` document), which is where the new order exists.
fn refresh_after_commit(s: &mut State, tx: &mut Tx) {
    s.focus.invalidate();
    read_elements_on_screen(s, tx, |s, _elements, tx| {
        read_elements_on_screen(s, tx, |s, elements, tx| {
            s.focus.store(&s.screen, elements, tx.t());
        });
    });
}

/// `focus-visible:-top-1` (Dioxus `CardTrigger`): the 4 pt lift a focused card takes. Views add
/// it with `El::offset(0.0, focus_lift(s, key))`, animated on the element's `motion::LIFT`
/// spring, so focus raises the card on the same 200 ms curve as Dioxus.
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
pub fn refresh_snapshot(tx: &mut Tx) {
    // Unscoped by design: Tab traversal is Rune's own and the debug scene that uses this never
    // switches screens mid-change. Product screens refresh through `refresh_on_layout`.
    tx.read_elements(|s: &mut State, elements, tx| s.focus.store(&s.screen, elements, tx.t()));
}

/// `El::on_layout_tx` observer for a structural node (the shell's content wrapper, a dialog, a
/// screen root): keep the snapshot equal to the layout now on screen. Layout observers fire only
/// when the box actually moves or resizes, so an idle screen costs nothing, and the first arrow
/// press after a screen switch, dialog open or data load resolves from current geometry instead of
/// refreshing lazily and coming back empty.
pub fn refresh_on_layout(s: &mut State, _rect: [f32; 4], tx: &mut Tx) {
    refresh(s, tx);
}

/// `El::on_any_press` observer for a screen root: a click or tap on a focusable makes it the
/// focus origin for the next arrow press, and the styled one. Rune focuses a control on pointer
/// press by itself; this only mirrors that into [`FocusState::current`], from the snapshot (the
/// press runs before focus lands, so reading the frame here would still show the old focus).
pub fn refresh_on_press(
    s: &mut State,
    _button: rune::PointerButton,
    p: rune::PointerEvent,
    tx: &mut Tx,
) {
    let allow_inert = !modal_open(s);
    if let Some(key) = hit(&s.focus.items, p.window_x, p.window_y, allow_inert) {
        s.focus.current = Some(key.to_owned());
        s.focus.clear_pending();
        return;
    }
    // The very first press of a screen can arrive before any snapshot exists (nothing has asked
    // for one yet). Mirror it after this change's layout, once, instead of dropping it.
    if s.focus.snapped {
        return;
    }
    let (x, y) = (p.window_x, p.window_y);
    read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
        s.focus.store(&s.screen, elements, tx.t());
        let allow_inert = !modal_open(s);
        if let Some(key) = hit(&s.focus.items, x, y, allow_inert).map(str::to_owned) {
            s.focus.current = Some(key);
            s.focus.clear_pending();
        }
    });
}

fn land(s: &mut State, tx: &mut Tx, key: String) {
    land_at(s, tx, key, true);
}

/// [`land`] with the reveal step optional: hover focus moves the same focus state without
/// scrolling (`focus-navigation.js` focuses on hover with `preventScroll`).
fn land_at(s: &mut State, tx: &mut Tx, key: String, reveal: bool) {
    let screen = screen_id(&s.screen);
    if s.focus.remembered.get(&screen) != Some(&key) {
        s.focus.remembered.insert(screen, key.clone());
    }
    s.focus.set_pending(key.clone(), false, tx.t());
    tx.focus(key.clone(), true);
    if reveal {
        // Dioxus `scroll-animation.js`: reveal the focused element on a 220 ms ease-out, just far
        // enough, cancelling any glide still running (a request to where it already is stops it).
        // `pre_jump(false)` keeps a long first reveal travelling from the top instead of cutting
        // two viewports ahead, which would be a visible jump Dioxus never makes.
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

/// Declare the padding a scroll viewport keeps between a revealed element and its edge, like
/// CSS `scroll-padding` / Dioxus `scroll-py-*`. Screens call this from their first-layout hook
/// (or `on_enter`) with the value their viewport uses; unregistered viewports scroll flush.
pub fn set_scroll_margin(s: &mut State, viewport: impl Into<String>, margin: f32) {
    s.focus
        .scroll_margins
        .insert(viewport.into(), margin.max(0.0));
}

// --- Scroll reveal: a direct port of `scroll-animation.js`'s nearest rule. ---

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

/// `targetScrollTop` / `targetScrollLeft` in `scroll-animation.js` with `block: nearest`
/// (already-visible and taller-than-viewport elements stay put; otherwise align to the edge
/// the element crossed, with the viewport's padding). Rune clamps to the content's ends.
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
    read_elements_on_screen(s, tx, |s: &mut State, elements, tx| {
        s.focus.store(&s.screen, elements, tx.t())
    });
}

/// `Tx::read_elements` scoped to the screen that asked for it. The read is deferred until after
/// the handler that asked, and that handler may itself have changed `State::screen` (navigate,
/// Back). The elements on screen then belong to a different screen, so the callback is dropped
/// instead of resolving focus against controls the user has already left. That is how a queued
/// arrow, or a screen's pending autofocus, used to land on the new screen's header chrome.
fn read_elements_on_screen(
    s: &State,
    tx: &mut Tx,
    f: impl FnOnce(&mut State, &[ElementInfo], &mut Tx) + 'static,
) {
    let screen = screen_id(&s.screen);
    tx.read_elements(move |s: &mut State, elements, tx| {
        if screen_id(&s.screen) == screen {
            f(s, elements, tx);
        }
    });
}

/// Whether a modal layer owns input right now. The snapshot keeps the geometry of the screen
/// underneath (it did not move), and those items are candidates again the moment the dialog
/// closes, even if the next commit has not rebuilt them without the inert flag yet.
fn modal_open(s: &State) -> bool {
    s.dialogs.open.is_some() || s.shell.session_dialog || s.focus.demo.dialog
}

fn screen_id(screen: &Screen) -> String {
    // `Screen` derives Debug; going through it keeps this module independent of the enum's
    // variant list while still giving each profile/settings page its own slot.
    format!("{screen:?}")
}

/// The element path of `screen`'s content wrapper (`shell/content/...`) in this element listing.
/// Every product route draws its body inside that keyed wrapper, so its path identifies which
/// screen a layout read's body controls belong to. Scene screens draw their own tree: no wrapper.
fn content_path<'a>(screen: &Screen, elements: &'a [ElementInfo]) -> Option<&'a str> {
    if !crate::shell::has_chrome(screen) {
        return None;
    }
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

// --- Geometry: a direct port of `directionScore` / `fallbackCandidate` from the JS engine. ---

fn center(rect: [f32; 4]) -> (f32, f32) {
    (rect[0] + rect[2] * 0.5, rect[1] + rect[3] * 0.5)
}

/// Whether the spans `[a, a + a_len]` and `[b, b + b_len]` share more than a point.
fn spans_overlap(a: f32, a_len: f32, b: f32, b_len: f32) -> bool {
    a < b + b_len && b < a + a_len
}

/// Centre-to-centre travel, except that a candidate sharing the origin's span across the
/// direction of travel counts as straight ahead (no sideways drift). Without that, a wide row's
/// centre sits far from a small control above it: Down from the header Back button skipped the
/// first full-width settings row for the second (its centre is closer to the 60° cone), and Up
/// from a row preferred the header over a control right above it.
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

/// Best candidate key in `dir` from `origin`, or `None` at an edge.
fn nearest<'a>(
    items: &'a [FocusItem],
    origin: &str,
    dir: NavDirection,
    allow_inert: bool,
) -> Option<&'a str> {
    let origin_rect = items.iter().find(|i| i.key == origin)?.rect;
    let pick = |max_angle: f32| {
        let mut best: Option<(f32, &str)> = None;
        for item in items {
            if item.key == origin || (item.inert && !allow_inert) {
                continue;
            }
            let Some(score) = direction_score(dir, origin_rect, item.rect, max_angle) else {
                continue;
            };
            if best.is_none_or(|(b, _)| score < b) {
                best = Some((score, item.key.as_str()));
            }
        }
        best
    };
    pick(MAX_NAVIGATION_ANGLE)
        .or_else(|| pick(MAX_REGION_FALLBACK_ANGLE))
        .map(|(_, key)| key)
}

// --- Demo screen (`--scene focus-grid`): two header buttons over a wrapped, scrolling grid. ---

/// Demo-only state for the `focus-grid` scene.
#[derive(Default)]
pub struct DemoState {
    /// Whether the sample modal dialog is open.
    pub dialog: bool,
    /// The last card/button pressed through `activate_focused`, shown in the header.
    pub pressed: Option<String>,
    /// How many presses reached a control, so the input→focus→Space path can prove "once".
    pub presses: u32,
}

const DEMO_CARDS: [&str; 14] = [
    "Hollow Knight",
    "Hades",
    "Celeste",
    "Tunic",
    "Dead Cells",
    "Stardew Valley",
    "Rogue Legacy 2",
    "Ori and the Blind Forest",
    "Cuphead",
    "Bastion",
    "Katana Zero",
    "Super Meat Boy",
    "Undertale",
    "Shovel Knight",
];

/// Card widths cycle so the wrapped grid is not a perfectly uniform sheet: four cards fit a
/// 1000 pt window (the size the tests use) and five fit the app's 1280 pt window.
const CARD_WIDTHS: [f32; 4] = [216.0, 228.0, 204.0, 240.0];
const CARD_HEIGHT: f32 = 220.0;

// Linear sRGB literals (Rune's `Color` channels are linear), converted from the sRGB hex in
// the comments so the demo reads like the rest of the launcher's dark surface.
const fn lin(r: f32, g: f32, b: f32, a: f32) -> Color {
    Color { r, g, b, a }
}
/// `#0e0f14`
const BG: Color = lin(0.0044, 0.0048, 0.0070, 1.0);
/// `#1f2129`
const CARD: Color = lin(0.0137, 0.0152, 0.0222, 1.0);
/// `#e8ecf5`
const CARD_TEXT: Color = lin(0.8070, 0.8388, 0.9131, 1.0);
/// `#8c93a8`
const MUTED: Color = lin(0.2623, 0.2918, 0.3916, 1.0);
/// `#73a8ff`
const ACCENT: Color = lin(0.1714, 0.3916, 1.0, 1.0);
/// `#293042`
const CARD_FOCUSED: Color = lin(0.0222, 0.0296, 0.0545, 1.0);
/// `#171a21`
const DIALOG: Color = lin(0.0086, 0.0103, 0.0152, 1.0);
/// A 6%-white hairline for unfocused cards.
const HAIRLINE: Color = lin(1.0, 1.0, 1.0, 0.06);

/// First laid-out frame: focus the remembered key or the first focusable. `on_mount` is too
/// early (no layout yet, so nothing is focusable), and without focus no key reaches `on_key`.
fn demo_boot(s: &mut State, _rect: [f32; 4], tx: &mut Tx) {
    if s.focus.booted {
        return;
    }
    s.focus.booted = true;
    // Dioxus `focus-grid` stand-in for `CardGridViewport`'s `scroll-py-6` at this window size.
    set_scroll_margin(s, "demo/scroll", 24.0);
    // A scene may seed the key it wants on screen; the app's first launch has none.
    match s.focus.current().map(str::to_owned) {
        Some(key) => focus_key(s, tx, key),
        None => on_screen_changed(s, tx),
    }
}

fn demo_key(s: &mut State, ev: &KeyEvent, tx: &mut Tx) -> bool {
    let dir = match ev.key {
        Key::Up => Some(NavDirection::Up),
        Key::Down => Some(NavDirection::Down),
        Key::Left => Some(NavDirection::Left),
        Key::Right => Some(NavDirection::Right),
        _ => None,
    };
    if let Some(dir) = dir {
        return move_focus(s, tx, dir);
    }
    if ev.key == Key::Tab {
        // Rune's own Tab traversal moves focus after this handler; pick the result up.
        refresh_snapshot(tx);
    }
    // Space / Return are left to Rune: it presses the focused control itself, which is the same
    // press the window capture hook's synthetic key routes. Handling them here would activate a
    // second time.
    false
}

fn ring(focused: bool) -> Color {
    if focused { ACCENT } else { HAIRLINE }
}

fn header_button(s: &State, key: &str, label: &str) -> El {
    let focused = s.focus.current() == Some(key);
    let key_owned = key.to_owned();
    let label_owned = label.to_owned();
    el().key(key)
        .role("button")
        .label(label)
        .focusable(true)
        .press_on_return()
        .size(160.0, 48.0)
        .radius(12.0)
        .fill(CARD)
        .border(2.0, ring(focused))
        .center()
        .on_press(move |s: &mut State| {
            s.focus.demo.pressed = Some(key_owned.clone());
            s.focus.demo.presses += 1;
        })
        .child(
            text(label_owned)
                .font(TextStyle::new(18.0, 600.0))
                .color(CARD_TEXT),
        )
}

fn card(s: &State, i: usize) -> El {
    let key = format!("grid/card-{i}");
    let focused = s.focus.current() == Some(key.as_str());
    let name = DEMO_CARDS[i % DEMO_CARDS.len()];
    let width = CARD_WIDTHS[i % CARD_WIDTHS.len()];
    let key_owned = key.clone();
    el().key(key)
        .role("button")
        .label(name)
        .focusable(true)
        .press_on_return()
        .size(width, CARD_HEIGHT)
        .radius(16.0)
        .fill(if focused { CARD_FOCUSED } else { CARD })
        .border(3.0, ring(focused))
        .padding(16.0)
        .on_press(move |s: &mut State| {
            s.focus.demo.pressed = Some(key_owned.clone());
            s.focus.demo.presses += 1;
        })
        .child(
            col()
                .justify_end()
                .w_full()
                .h_full()
                .gap(6.0)
                .child(
                    text(name)
                        .truncate()
                        .font(TextStyle::new(20.0, 700.0))
                        .color(CARD_TEXT),
                )
                .child(
                    text(format!("Card {}", i + 1))
                        .truncate()
                        .font(TextStyle::new(14.0, 400.0))
                        .color(MUTED),
                ),
        )
}

fn demo_dialog(s: &State) -> Option<El> {
    if !s.focus.demo.dialog {
        return None;
    }
    let button = |key: &'static str, label: &str| {
        let focused = s.focus.current() == Some(key);
        let key_owned = key.to_owned();
        el().key(key)
            .role("button")
            .label(label)
            .focusable(true)
            .press_on_return()
            .size(180.0, 48.0)
            .radius(12.0)
            .fill(CARD)
            .border(2.0, ring(focused))
            .center()
            .on_press(move |s: &mut State| {
                s.focus.demo.pressed = Some(key_owned.clone());
                s.focus.demo.presses += 1;
            })
            .child(
                text(label.to_owned())
                    .font(TextStyle::new(17.0, 600.0))
                    .color(CARD_TEXT),
            )
    };
    Some(
        col()
            .key("dialog")
            .role("dialog")
            .label("Quit the game?")
            .absolute(340.0, 150.0)
            .size(600.0, 320.0)
            .radius(20.0)
            .padding(28.0)
            .gap(20.0)
            .fill(DIALOG)
            .border(2.0, ACCENT)
            // An open modal makes its outside ancestors inert, and keys only bubble to allowed
            // ancestors, so the dialog carries the arrow handler itself. (The real app routes
            // gamepad input from `App::on_key_capture`, which is outside this scope.)
            .on_key(demo_key)
            .modal(true, |s: &mut State| s.focus.demo.dialog = false)
            .child(
                text("Quit the game?")
                    .font(TextStyle::new(24.0, 700.0))
                    .color(CARD_TEXT),
            )
            .child(
                text("Your session will end and the launcher will close.")
                    .font(TextStyle::new(16.0, 400.0))
                    .color(MUTED),
            )
            .child(
                row()
                    .gap(12.0)
                    .child(button("dialog/quit", "Quit game"))
                    .child(button("dialog/keep", "Keep playing")),
            ),
    )
}

/// The `focus-grid` proof scene: two header buttons over a wrapped grid of 14 cards inside a
/// scroll viewport shorter than the grid, plus an optional modal dialog.
pub fn demo_view(s: &State, _cx: &mut Cx<State>) -> El {
    let status = match &s.focus.demo.pressed {
        Some(pressed) => format!("Activated: {pressed}"),
        None => "Enter / A activates the focused item".to_owned(),
    };

    let header = row()
        .key("demo/header")
        .w_full()
        .h(56.0)
        .gap(12.0)
        .items_center()
        .child(header_button(s, "header/profiles", "Profiles"))
        .child(header_button(s, "header/settings", "Settings"))
        .child(el().grow(1.0))
        .child(text(status).font(TextStyle::new(16.0, 500.0)).color(MUTED));

    let grid = row()
        .key("demo/grid")
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .children((0..DEMO_CARDS.len()).map(|i| card(s, i)));

    let scroll = col()
        .key("demo/scroll")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        .child(grid);

    let mut root = col()
        .key("demo/root")
        .w_full()
        .h_full()
        .padding(20.0)
        .gap(12.0)
        .fill(BG)
        .on_key(demo_key)
        .on_any_press(refresh_on_press)
        .on_layout_tx(demo_boot)
        .child(header)
        .child(scroll)
        .child(
            row().h(24.0).gap(16.0).child(
                text("D-pad / arrows move · A / Enter activates")
                    .font(TextStyle::new(14.0, 400.0))
                    .color(MUTED),
            ),
        );

    if let Some(dialog) = demo_dialog(s) {
        root = root.child(dialog);
    }
    root
}

#[cfg(test)]
mod tests;
