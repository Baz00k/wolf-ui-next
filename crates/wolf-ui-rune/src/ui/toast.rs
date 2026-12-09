//! Toast notifications. OWNER: feedback agent. The signatures at the bottom are a contract other
//! agents code against — keep them.
//!
//! Port of `crates/wolf-ui/src/components/primitives/toast.rs`. Auto-dismiss is a real Rune
//! timer: each toast mounts, records a deadline from `Tx::clock()` and asks `Tx::wake_at` for
//! that one wake. `poll` fires the dismissal when the clock reaches the deadline and asks for
//! the next remaining deadline. No polling wakes happen while no toast is on screen.
//!
//! Look matches Dioxus: a bottom-centre stack 64 pt above the bottom edge, 448 pt max width,
//! 12 pt gap, 16/12 padding, `rounded-lg`, one `text-sm font-semibold leading-6` line, and the
//! Dioxus tones (plain card 95 %, destructive 30 %). Dioxus has no success tone, so
//! [`ToastKind::Success`] renders exactly like [`ToastKind::Info`]. The optional description is
//! a Rune-only second line (Dioxus toasts are one line).
//!
//! Motion: a toast rises 12 pt and fades in over 200 ms; a dismissal fades it back down over
//! 160 ms while the stack glides into the freed slot over 200 ms. Most toasts are pushed by an
//! async result (a network reply, an image update), which is a commit no input caused; Rune would
//! mount such a toast in its final state, so [`Toasts::push`] asks the commit to animate. The
//! toast also enters in an instant commit, so the update that reports a result can still snap
//! everything else it changes (close a dialog, reload a library) without cutting the entrance.
//! [`Toasts::poll`] does the same for the exit, because a deadline wake is not an input either.

use std::time::Duration;

use rune::{El, Tx, col, el, row, text};

use crate::state::State;
use crate::theme::{border, motion, palette, radius, space, type_};

/// Dioxus `DEFAULT_AUTO_HIDE` (5 s). Errors and info both hide after it in Dioxus; use
/// [`Toasts::push_with`] with `None` for a persistent toast.
pub const DEFAULT_AUTO_HIDE: Duration = Duration::from_secs(5);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ToastKind {
    Info,
    Success,
    Error,
}

/// One visible toast.
#[derive(Debug, Clone)]
pub struct ToastMessage {
    pub id: u64,
    pub kind: ToastKind,
    pub title: String,
    pub description: Option<String>,
    /// `None` keeps it until dismissed.
    pub auto_hide: Option<Duration>,
    /// Set once the element mounts and the clock is readable.
    deadline: Option<f64>,
}

#[derive(Default)]
pub struct Toasts {
    next_id: u64,
    items: Vec<ToastMessage>,
}

impl Toasts {
    /// Show a toast; returns its id. Auto-dismisses after [`DEFAULT_AUTO_HIDE`] with no polling
    /// timer while idle.
    ///
    /// Takes the commit's [`Tx`]: a toast usually arrives from an async result, and asking for
    /// motion is what lets the entrance play in a commit no input caused ([`Tx::animated`]).
    pub fn push(
        &mut self,
        tx: &mut Tx,
        kind: ToastKind,
        title: impl Into<String>,
        description: Option<String>,
    ) -> u64 {
        self.push_with(tx, kind, title, description, Some(DEFAULT_AUTO_HIDE))
    }

    /// [`Toasts::push`] with an explicit lifetime; `None` keeps it on screen.
    pub fn push_with(
        &mut self,
        tx: &mut Tx,
        kind: ToastKind,
        title: impl Into<String>,
        description: Option<String>,
        auto_hide: Option<Duration>,
    ) -> u64 {
        // A toast is authored feedback even when a network reply or an image update brings it,
        // and those commits are unprompted: Rune would mount it at its final opacity and place.
        // Ask for the entrance here, the one place every toast passes through. `asked_motion`
        // survives a later `tx.instant()` in the same update, and the toast's `enter_in_instant`
        // then keeps the 200 ms rise and fade while the rest of that update snaps.
        tx.animated();
        let id = self.next_id;
        self.next_id = self.next_id.wrapping_add(1);
        self.items.push(ToastMessage {
            id,
            kind,
            title: title.into(),
            description,
            auto_hide,
            deadline: None,
        });
        id
    }

    pub fn messages(&self) -> &[ToastMessage] {
        &self.items
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Called from the toast element's `on_mount`: turn the relative duration into an absolute
    /// deadline and ask for the one wake that will dismiss it.
    fn arm(&mut self, id: u64, clock: f64, tx: &mut Tx) {
        if let Some(toast) = self.items.iter_mut().find(|toast| toast.id == id)
            && toast.deadline.is_none()
            && let Some(duration) = toast.auto_hide
        {
            let deadline = clock + duration.as_secs_f64();
            toast.deadline = Some(deadline);
            tx.wake_at(deadline);
        }
    }

    /// The app-wide poll hook: drop toasts whose deadline passed and wake for the next one.
    /// Returns true when the tree must rebuild. Costs one comparison per toast per poll; polls
    /// only run when something asked for them.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let changed = self.expire(clock);
        if changed {
            // A toast's deadline arrives as a wake, not as a key or a click, so Rune would call
            // this commit unprompted and unmount the toast in the frame it expires. Dismissal is
            // authored UI, so ask for the exit transition (and the stack's reflow) explicitly.
            // A commit an input already caused animates anyway, and an input handler's
            // `tx.instant()` still wins.
            tx.animated();
        }
        if let Some(next) = self
            .items
            .iter()
            .filter_map(|toast| toast.deadline)
            .min_by(f64::total_cmp)
        {
            tx.wake_at(next);
        }
        changed
    }

    /// The pure part of [`Toasts::poll`], for tests and for a host with its own clock.
    fn expire(&mut self, clock: f64) -> bool {
        let before = self.items.len();
        self.items
            .retain(|toast| toast.deadline.is_none_or(|deadline| clock < deadline));
        self.items.len() != before
    }
}

/// Bottom-center stack for the newest toast. A keyed absolute layer that is always mounted: it
/// paints nothing and has no handlers, so it never blocks hover or presses, but it must outlive
/// its last toast. A layer that unmounted with its last child would unmount that toast in the
/// same commit, cutting the exit fade Rune plays for it.
///
/// Dioxus renders `flex-col-reverse`, so the oldest toast sits closest to the bottom edge and
/// newer ones stack above it. A plain column draws the newest at the top when the list is
/// iterated newest-first, which is the same arrangement.
pub fn view_bottom(s: &State) -> El {
    let messages = s.toasts.messages();
    let c = palette();
    let mut stack = col()
        .key("toast-stack")
        .w_full()
        .max_w(448.0)
        // Fill the layer and pack the toasts at its bottom edge. A content-sized, bottom-aligned
        // stack would move its own top as it shrinks, carrying a departing toast down the screen
        // while it fades; a fixed-height stack keeps every exit where it was drawn while the
        // survivors reflow inside it.
        .h_full()
        .justify_end()
        .items_center()
        .gap(space::S3);
    for toast in messages.iter().rev() {
        stack = stack.child(toast_el(c, toast));
    }
    col()
        .key("toast-layer")
        .absolute(0.0, 0.0)
        .w_full()
        .h_full()
        .items_center()
        .justify_end()
        .px(space::S4)
        .pb(space::S16)
        .child(stack)
}

fn toast_el(c: &crate::theme::Palette, toast: &ToastMessage) -> El {
    // Dioxus tones: info is `bg-card/95 text-card-foreground border-border`; error is
    // `bg-destructive/30 text-destructive-foreground border-destructive`. There is no
    // success tone in Dioxus, so success messages use the info look.
    let (fill, border, title_color) = match toast.kind {
        ToastKind::Info | ToastKind::Success => (c.toast_card, c.border, c.card_foreground),
        ToastKind::Error => (
            c.destructive.alpha(0.3),
            c.destructive,
            c.destructive_foreground,
        ),
    };
    let id = toast.id;
    let mut body = col()
        .key("toast-text")
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S1)
        .child(
            text(toast.title.clone())
                .key("toast-title")
                .font(type_::TOAST)
                .color(title_color)
                .wrap(),
        );
    if let Some(description) = &toast.description {
        body = body.child(
            text(description.clone())
                .key("toast-description")
                .font(type_::TOAST_DESC)
                .color(title_color.alpha(0.8))
                .wrap(),
        );
    }
    el().key(format!("wolf-toast-{id}"))
        .role("status")
        .live_region(if toast.kind == ToastKind::Error {
            rune::LiveRegion::Assertive
        } else {
            rune::LiveRegion::Polite
        })
        .w_full()
        .items_center()
        .gap(space::S3)
        .radius(radius::LG)
        .border(border::HAIRLINE, border)
        .fill(fill)
        .px(space::S4)
        .py(space::S3)
        .transition(
            // Enter from 12 pt below and 98 % scale, fading in. The same effect reversed on the
            // way out (fade while moving back down), not an instant cut.
            rune::Transition::scale(0.98).combined(rune::Transition::offset(0.0, 12.0)),
        )
        // 200 ms in on the Dioxus curve, 160 ms out; timed, so each ends exactly on time and
        // leaves no invisible spring tail animating.
        .transition_motion(motion::TOAST_IN, motion::TOAST_OUT)
        // An async result often snaps the rest of its update (`tx.instant()`: close the dialog,
        // reload the library). The toast is new in that commit, so play its own entrance anyway;
        // without this the result's commit lands it fully visible. Unprompted commits are
        // already vetoed by `Toasts::push`'s `tx.animated()`.
        .enter_in_instant()
        // A toast leaving frees its slot at once, so the rest of the stack moves. Land those
        // moves on the same calm 200 ms spring instead of the commit's default.
        .motion(motion::TOAST_REFLOW)
        .on_mount(move |s: &mut State, tx: &mut Tx| {
            s.toasts.arm(id, tx.clock(), tx);
        })
        .child(
            row()
                .key("toast-row")
                .w_full()
                .items_center()
                .gap(space::S3)
                .child(body),
        )
}

/// Overlay layer drawn above every screen by `screens::view`.
pub fn viewport(s: &State) -> El {
    view_bottom(s)
}

#[cfg(test)]
mod tests;
