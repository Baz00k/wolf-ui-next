//! Toast notifications. OWNER: theme agent. The signatures at the bottom are a contract other
//! agents code against — keep them.
//!
//! Port of `crates/wolf-ui/src/components/primitives/toast.rs`. Auto-dismiss is a real Rune
//! timer: each toast mounts, records a deadline from `Tx::clock()` and asks `Tx::wake_at` for
//! that one wake. `poll` fires the dismissal when the clock reaches the deadline and asks for
//! the next remaining deadline. No polling wakes happen while no toast is on screen.

use std::time::Duration;

use rune::{El, Tx, col, el, row, text};

use crate::state::State;
use crate::theme::{motion, palette, radius, space, type_};

/// Dioxus `DEFAULT_AUTO_HIDE` (5 s).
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
    pub fn push(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        description: Option<String>,
    ) -> u64 {
        self.push_with(kind, title, description, Some(DEFAULT_AUTO_HIDE))
    }

    /// [`Toasts::push`] with an explicit lifetime; `None` keeps it on screen.
    pub fn push_with(
        &mut self,
        kind: ToastKind,
        title: impl Into<String>,
        description: Option<String>,
        auto_hide: Option<Duration>,
    ) -> u64 {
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

    pub fn clear(&mut self) {
        self.items.clear();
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
        if let Some(toast) = self.items.iter_mut().find(|toast| toast.id == id) {
            if toast.deadline.is_none()
                && let Some(duration) = toast.auto_hide
            {
                let deadline = clock + duration.as_secs_f64();
                toast.deadline = Some(deadline);
                tx.wake_at(deadline);
            }
        }
    }

    /// The app-wide poll hook: drop toasts whose deadline passed and wake for the next one.
    /// Returns true when the tree must rebuild. Costs one comparison per toast per poll; polls
    /// only run when something asked for them.
    pub fn poll(&mut self, clock: f64, tx: &mut Tx) -> bool {
        let changed = self.expire(clock);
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

/// App poll hook (`AppSpec::poll`). Wires toast expiry and the apps screen's 15 s / 60 s refresh
/// into the one poll Rune already runs.
pub fn poll(s: &mut State, clock: f64, tx: &mut Tx) -> bool {
    let toasts = s.toasts.poll(clock, tx);
    // Chained per the wolf-ui-rune README: there is only one poll fn pointer.
    let apps = crate::screens::apps::poll(s, clock, tx);
    toasts || apps
}

/// Bottom-center stack for the newest toast. A keyed absolute layer: zero cost when empty and
/// no hit target (the layer has no handlers), so it never blocks hover or presses.
pub fn view_bottom(s: &State) -> El {
    let messages = s.toasts.messages();
    if messages.is_empty() {
        return el();
    }
    let c = palette();
    let mut stack = col()
        .key("toast-stack")
        .w_full()
        .max_w(448.0)
        .items_center()
        .gap(space::S3);
    for toast in messages {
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
    let (fill, border, title_color, desc_color) = match toast.kind {
        ToastKind::Info => (
            c.toast_card,
            c.border,
            c.card_foreground,
            c.muted_foreground,
        ),
        ToastKind::Success => (
            c.card,
            c.success.alpha(0.45),
            c.success_text,
            c.success_text.alpha(0.8),
        ),
        ToastKind::Error => (
            c.destructive.alpha(0.3),
            c.destructive,
            c.destructive_foreground,
            c.destructive_foreground.alpha(0.85),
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
                .color(desc_color)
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
        .border(1.0, border)
        .fill(fill)
        .px(space::S4)
        .py(space::S3)
        .shadow(8.0, 24.0, rune::Color::BLACK.alpha(0.45))
        .transition(rune::Transition::scale(0.98).combined(rune::Transition::offset(0.0, 12.0)))
        .motion(motion::TOAST_IN)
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
mod tests {
    use super::*;

    #[test]
    fn expired_toasts_are_dropped_and_the_rest_stay() {
        let mut toasts = Toasts::default();
        let a = toasts.push(ToastKind::Info, "Saved", None);
        let b = toasts.push(ToastKind::Error, "Failed", Some("Try again".into()));
        // Arm both at t=0 with the 5 s default.
        for item in &mut toasts.items {
            item.deadline = Some(5.0);
        }
        let _ = (a, b);
        assert!(!toasts.expire(4.5), "nothing expires yet");
        assert_eq!(toasts.messages().len(), 2);
        assert!(toasts.expire(5.0), "both expire at the deadline");
        assert!(toasts.is_empty());
    }

    #[test]
    fn empty_viewport_has_no_layer() {
        fn view(_: &State, _: &mut rune::Cx<State>) -> El {
            viewport(&State::default())
        }
        let mut rt = rune::Runtime::new(
            State::default(),
            view,
            (800.0, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.frame(0.0);
        assert!(
            !rt.elements()
                .iter()
                .any(|e| e.key.as_deref() == Some("toast-layer"))
        );
    }
}
