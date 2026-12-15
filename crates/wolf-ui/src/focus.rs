//! The one focus system, applied through Rune: [`wolf_ui_core::focus`] decides where focus
//! goes, and this module feeds it Rune's element reads and applies its decisions with `Tx`.
//!
//! Rects only reach a handler through the deferred `Tx::read_elements`, so navigation runs from a
//! snapshot refreshed by `on_layout` observers and re-read once from the presented frame when a
//! commit since the last read may have changed the focusable set. Nothing runs per frame.

use std::collections::HashMap;

use rune::{ElementInfo, Key, KeyEvent, Mods, ScrollGlide, Tx};
use wolf_ui_core::focus::{
    ActivationEcho, Focus, Navigation, Node, PageTarget, Pointer, PointerFocus, Scope,
};

use crate::state::{Screen, State};
use crate::theme::motion;

pub use wolf_ui_core::focus::NavDirection;

/// The screen-entry focus policy, one for every screen: on entering a screen, focus goes back to
/// the control the user left there ([`remember`]) or, with nothing remembered, to the screen's
/// entry control ([`crate::screens::entry_focus`]) once the screen has laid out. While that
/// control does not exist yet the screen's first candidate stands in.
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
    /// The product focus and the geometry snapshot it navigates from. Its asks are Rune's
    /// `Tx::focus` (resolved when the asking change commits) and `Tx::focus_when_shown` (kept by
    /// Rune until an element with the key shows).
    core: Focus,
    /// Where the current screen's entry focus stands.
    entry: Entry,
    /// Last focused key per screen (each profile's library has its own), so Back restores focus.
    remembered: HashMap<Screen, String>,
    /// The key `activate_focused` synthesised, waiting for its one echo through
    /// `input::on_key_capture`.
    activation_echo: ActivationEcho<Key>,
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
        self.core.current()
    }

    /// Test seam: the geometry snapshot's keyed rects, in tree order.
    #[cfg(test)]
    pub fn item_rects(&self) -> Vec<(String, [f32; 4])> {
        self.core
            .candidates()
            .map(|(key, rect)| (key.to_owned(), rect))
            .collect()
    }

    /// The Confirm verb `key` declared in the last snapshot ([`crate::ui::interactive::Confirm`]):
    /// the footer's Confirm hint.
    pub fn confirm_of(&self, key: &str) -> Option<&str> {
        self.core.confirm_of(key)
    }

    /// A scene starts with `key` focused: the views draw it from the first frame, and the screen's
    /// first laid-out frame focuses it in place of the entry control. For scenes, which have no
    /// frame to focus from; the interactive path is [`focus_key`].
    #[cfg(any(test, feature = "dev-scenes"))]
    pub fn seed(&mut self, key: impl Into<String>) {
        let key = key.into();
        self.core.mirror(key.clone());
        self.entry = Entry::Seeded(key);
    }

    /// A view commit is being built. The root views call this once per build; asks made before it
    /// resolve in it.
    pub fn committing(&self) {
        self.core.committing();
    }

    /// Whether the key now arriving through the window capture hook is the synthetic activation
    /// key `activate_focused` sent, taking that pending echo when it matches. The capture hook
    /// must then fall through so Rune presses the focused control; it is one press, not another
    /// Confirm, and never OS auto-repeat (the synthetic key has no key-up).
    pub fn take_activation_echo(&mut self, key: &Key) -> bool {
        self.activation_echo.take(key)
    }

    fn store(&mut self, screen: &Screen, elements: &[ElementInfo]) {
        let content = crate::shell::content_key(screen);
        let scope = Scope {
            content: &content,
            content_prefix: crate::shell::CONTENT_PREFIX,
            header: crate::shell::HEADER_KEY,
        };
        let stored = self.core.store(elements, node, scope);
        #[cfg(test)]
        if stored {
            self.stores += 1;
        }
        #[cfg(not(test))]
        let _ = stored;
    }

    /// View commits built so far (a test seam for idle checks).
    #[cfg(test)]
    pub fn commits(&self) -> u64 {
        self.core.commits()
    }
}

/// What the focus rules need of one Rune element. Rune reports `inert` for everything behind an
/// open modal, and lists a disabled control as not focusable.
fn node(e: &ElementInfo) -> Node<'_> {
    Node {
        key: e.key.as_deref(),
        path: &e.path,
        rect: e.rect,
        focusable: e.focusable,
        focused: e.focused,
        inert: e.inert,
        exiting: e.exiting,
        scroll_axes: e.scroll_axes,
        scrolled: e.scrolled,
        confirm: e.description.as_deref(),
    }
}

/// Move focus to the geometric neighbour in `dir`. Returns false at an edge (nothing moved).
pub fn move_focus(s: &mut State, tx: &mut Tx, dir: NavDirection) -> bool {
    // One focus model: a request this module made (not yet committed) wins over Rune's realized
    // focus, which wins over the last key seen. Starting from a key Rune has not caught up to
    // resolves the arrow from a control that is no longer the visible focus.
    s.focus.core.reconcile(tx.focused());
    let origin = s.focus.core.origin(tx.focused());

    match s.focus.core.navigate(origin.as_deref(), dir, modal_open(s)) {
        Navigation::Move(key) => {
            land(s, tx, key);
            return true;
        }
        Navigation::Edge => return false,
        Navigation::Reread => {}
    }

    // No snapshot of the frame on screen (a commit since the last read, or focus is on a key the
    // snapshot does not have): read the presented frame after this handler, then move in the
    // same frame.
    read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
        s.focus.store(&s.screen, elements);
        // The origin as of the press, else whatever the read adopted from Rune.
        if let Some(key) = s.focus.core.navigate_read(origin, dir, modal_open(s)) {
            land(s, tx, key);
        }
    });
    true
}

/// Activate (press) the focused element, as Enter / gamepad A would. Returns false if none.
pub fn activate_focused(s: &mut State, tx: &mut Tx) -> bool {
    s.focus.core.reconcile(tx.focused());
    let Some(key) = s.focus.core.origin(tx.focused()) else {
        // Nothing focused: make the first candidate focusable instead of doing nothing.
        read_elements_on_screen(s, tx, |s: &mut State, elements, tx| {
            s.focus.store(&s.screen, elements);
            if let Some(key) = s.focus.core.first(modal_open(s)) {
                land(s, tx, key);
            }
        });
        return false;
    };

    // One focus model: the product key is the truth. Make Rune focus it in this same change so
    // the synthetic press below is routed to the control the ring is on, even when Rune's focus
    // still lagged (Rune resolves a `Tx::focus` before the queued key).
    if tx.focused() != Some(key.as_str()) {
        s.focus.core.activate(key.clone(), true);
        tx.focus(key, true);
    } else {
        s.focus.core.activate(key, false);
    }
    // Return commits a text field; Space presses any other focused control (Rune's rule).
    let key = if tx.text_focused() {
        Key::Enter
    } else {
        Key::Text(" ".to_owned())
    };
    s.focus.activation_echo.arm(key.clone());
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
    let Some(PageTarget { key, step }) = s.focus.core.page_target(pages, tx.focused()) else {
        return false;
    };
    tx.scroll_page(key, step);
    true
}

/// Hover focus: a moving mouse focuses the control under it, so every input shares one focus
/// state. Unlike [`land`] a hover never scrolls (moving content under the cursor would fight the
/// mouse) and ignores touch and moves with a button held, so taps and pans cannot steal focus.
pub fn hover_at(s: &mut State, tx: &mut Tx, p: &rune::PointerEvent) {
    if p.touch() || p.pressing {
        return;
    }
    focus_under(s, tx, p.window_x, p.window_y, Pointer::Hover);
}

/// A pointer or touch press anywhere (the root and every dialog panel forward theirs here): the
/// control under it becomes the shared focus, so the next arrow press resumes from the card the
/// user clicked or tapped.
///
/// Rune's own press focus hides the ring, which would undo the look hovering just gave the
/// control, so a mouse press lands the focus hover does. A tap keeps Rune's rule (no ring) and is
/// only mirrored.
pub fn pointer_pressed(s: &mut State, tx: &mut Tx, p: &rune::PointerEvent) {
    let touch = p.touch() || tx.touch_tap();
    focus_under(s, tx, p.window_x, p.window_y, Pointer::Press { touch });
}

fn focus_under(s: &mut State, tx: &mut Tx, x: f32, y: f32, why: Pointer) {
    // Controls not built on `ui::interactive` are recognised from the snapshot. Reads run in the
    // order they are asked, so this one is stored before the pick below resolves.
    if !s.focus.core.snapped() {
        refresh(s, tx);
    }
    // Settle our own focus request against Rune's commit before comparing with it.
    s.focus.core.reconcile(tx.focused());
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
                    if !s.focus.core.has(&key, modal_open(s)) {
                        return;
                    }
                    key
                }
            };
            // `shown` is the control Rune drew the focus ring on when the pointer moved.
            match s.focus.core.pointer(why, &key, shown.as_deref()) {
                PointerFocus::Stay => {}
                PointerFocus::Mirror => s.focus.core.mirror(key),
                PointerFocus::Land => land_at(s, tx, key, false),
            }
        },
    );
}

/// The screen just changed ([`crate::screens::navigate`]): the screen-entry focus policy.
///
/// With a control remembered on this screen (Back), focus returns to it right now, so a burst of
/// keys continues from where the user came from even while the grid is still loading. With
/// nothing remembered the screen owes its entry focus, placed by [`resolve_entry`].
pub fn screen_entered(s: &mut State, tx: &mut Tx) {
    s.focus.core.invalidate();
    match s.focus.remembered.get(&s.screen).cloned() {
        Some(key) => {
            s.focus.entry = Entry::Placed;
            s.focus.core.ask(key.clone(), true);
            tx.focus_when_shown(key, true);
        }
        None => s.focus.entry = Entry::Owed,
    }
}

/// Place the current screen's entry focus if it is still owed: a scene's seed, else the screen's
/// entry control (`entry_key`), else its first candidate standing in until [`entry_ready`]. The
/// screen's first laid-out frame calls this: navigation happens before new elements have rects.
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

/// Wolf data landed (`api::commit`): while the screen's first candidate is standing in for an
/// entry control that was still loading, the entry control takes over as soon as this data builds
/// it (`entry`: the screen's [`crate::screens::entry_focus`]). Every screen gets this from the one
/// place data lands, so a screen whose sections load into placeholder rows of the same size
/// (Settings) needs no layout change to hand focus over.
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
    s.focus.core.mirror(key);
    after_commit(s, tx, move |s, elements, tx| {
        s.focus.store(&s.screen, elements);
        // Nothing when Rune returned focus (or a claim made since is waiting for its control).
        let landed = elements.iter().any(|e| e.focused);
        let target = s.focus.core.return_target(landed, was, modal_open(s), || {
            crate::screens::entry_focus(s)
        });
        if let Some(key) = target {
            land(s, tx, key);
        }
    });
}

/// Where `key` was drawn in the last snapshot. A dialog notes its opener's place when it opens:
/// behind an open modal Rune reports no focusable controls, so the place is not known later.
pub fn rect_of(s: &State, key: &str) -> Option<[f32; 4]> {
    s.focus.core.rect_of(key)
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
    s.focus.core.invalidate();
    if let Some(key) = s.focus.remembered.get(&s.screen).cloned() {
        s.focus.core.ask(key.clone(), true);
        tx.focus_when_shown(key, true);
        return;
    }
    read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
        // A specific control can claim focus while the screen is still drawing: a library that
        // lands before its first frame calls `focus_after_load`, whose `focus_when_shown` Rune
        // keeps until the card mounts. Landing the first candidate here would replace that ask.
        let claimed = s.focus.core.awaiting_shown();
        s.focus.store(&s.screen, elements);
        if claimed {
            return;
        }
        if let Some(key) = s.focus.core.first_or_blur(modal_open(s)) {
            land(s, tx, key);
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
    s.focus.core.invalidate();
    s.focus.core.cancel_ask();
}

/// Remember `key` as the focus to restore when the current screen is shown again, without moving
/// focus and without touching the snapshot.
///
/// Must run synchronously, on the screen being left: a snapshot read is deferred, and by then the
/// screen has changed, so the outgoing card would be remembered under the *new* screen's slot.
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
    if s.focus.core.lands_now(&key, modal_open(s)) {
        land(s, tx, key);
        return;
    }
    read_elements_on_screen(s, tx, move |s: &mut State, elements, tx| {
        s.focus.store(&s.screen, elements);
        if let Some(key) = s.focus.core.key_or_first(key, modal_open(s)) {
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
    s.focus.core.ask(key.clone(), false);
    tx.focus(key, true);
}

/// [`request`] for a control that mounts a change later (a library that arrives after the route
/// drew its skeleton). Rune keeps the ask until an element with this key shows, then focuses it,
/// so the first card takes focus when the data lands instead of the header staying focused.
pub fn request_when_shown(s: &mut State, tx: &mut Tx, key: impl Into<String>) {
    let key = key.into();
    s.focus.core.ask(key.clone(), true);
    tx.focus_when_shown(key, true);
}

/// Move focus to `key` after a change that re-orders keyed controls without moving any box (a
/// card grid being sorted). The screen brings the view back to its own anchor (the grid asks for
/// offset 0).
///
/// [`focus_key`] would reveal `key` from the snapshot taken *before* the re-order, gliding to the
/// card's old position. This asks for the focus without any reveal; the re-order's commit retires
/// the old snapshot, so the next arrow reads the new order.
pub fn request_after_reorder(s: &mut State, tx: &mut Tx, key: impl Into<String>) {
    request_when_shown(s, tx, key);
}

/// Run `f` with the elements of the frame this change commits, once it is on screen.
/// `Tx::read_elements` runs before this change's view commit, so a read taken now still describes
/// the layout being replaced, and a read queued *from* a read waits for the next frame. A change
/// applied outside a frame (`AppHandle::update`: a gamepad press, a Wolf reply) commits after that
/// frame's reads, so the read is queued again until a view commit has happened since the ask: a
/// few frames at most.
fn after_commit(
    s: &State,
    tx: &mut Tx,
    f: impl FnOnce(&mut State, &[ElementInfo], &mut Tx) + 'static,
) {
    /// Frames to wait for the commit. A change that commits nothing has nothing to wait for.
    const FRAMES: u8 = 4;
    let asked = s.focus.core.commits();
    when_committed(s, tx, asked, FRAMES, Box::new(f));
}

type ElementsFn = Box<dyn FnOnce(&mut State, &[ElementInfo], &mut Tx)>;

fn when_committed(s: &State, tx: &mut Tx, asked: u64, frames: u8, f: ElementsFn) {
    read_elements_on_screen(s, tx, move |s, elements, tx| {
        if s.focus.core.commits() != asked {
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
    s.focus.core.ask(key.clone(), false);
    tx.focus(key.clone(), true);
    if reveal {
        // Reveal the focused element on a 220 ms ease-out, just far enough, cancelling any glide
        // still running (a request to where it already is stops it). `pre_jump(false)` keeps a
        // long first reveal travelling from the top instead of cutting two viewports ahead, which
        // would be a visible jump.
        match s.focus.core.reveal(&key) {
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
    s.focus.core.set_scroll_margin(viewport.into(), margin);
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

#[cfg(test)]
mod tests;
#[cfg(test)]
mod wiring_tests;
