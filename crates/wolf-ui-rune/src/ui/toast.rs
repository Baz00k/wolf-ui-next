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
///
/// Dioxus renders `flex-col-reverse`, so the oldest toast sits closest to the bottom edge and
/// newer ones stack above it. A plain column draws the newest at the top when the list is
/// iterated newest-first, which is the same arrangement.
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

    #[test]
    fn newest_toast_sits_above_the_older_one_and_ends_64pt_up() {
        fn view(s: &State, _: &mut rune::Cx<State>) -> El {
            viewport(s)
        }
        let mut rt = rune::Runtime::new(
            State::default(),
            view,
            (1920.0, 1080.0),
            rune::Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.toasts.push(ToastKind::Info, "Old", None);
            s.toasts.push(ToastKind::Error, "New", None);
        });
        rt.frame(0.0);
        let elements = rt.elements();
        let index = |key: &str| {
            elements
                .iter()
                .position(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("{key}"))
        };
        // Dioxus `flex-col-reverse`: the first-pushed toast is closest to the bottom edge.
        assert!(index("wolf-toast-1") < index("wolf-toast-0"));
        let oldest = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("wolf-toast-0"))
            .unwrap();
        let newest = elements
            .iter()
            .find(|e| e.key.as_deref() == Some("wolf-toast-1"))
            .unwrap();
        assert_eq!(oldest.rect[2], 448.0, "w-[min(28rem,100vw-2rem)]");
        assert!(
            (oldest.rect[1] + oldest.rect[3] - (1080.0 - 64.0)).abs() < 0.5,
            "bottom-16"
        );
        assert!(
            newest.rect[1] + newest.rect[3] <= oldest.rect[1] + 0.5,
            "newest stacks above"
        );
    }

    #[test]
    fn success_toast_uses_the_info_tone() {
        fn view(s: &State, _: &mut rune::Cx<State>) -> El {
            viewport(s)
        }
        let mut rt = rune::Runtime::new(
            State::default(),
            view,
            (800.0, 600.0),
            rune::Env::new(true, 1.0),
        );
        rt.update(|s, _| {
            s.toasts.push(ToastKind::Success, "Saved", None);
        });
        rt.frame(0.0);
        let toast = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some("wolf-toast-0"))
            .expect("toast");
        assert_eq!(
            toast.fill,
            crate::theme::palette().toast_card,
            "Dioxus has no success tone; success messages use bg-card/95"
        );
    }
}
