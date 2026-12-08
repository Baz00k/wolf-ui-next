//! The app frame every screen lives in: header (back / title / settings / end session), the
//! bottom action-hint footer, safe-area padding and the session-stop dialog. OWNER: shell agent.
//!
//! Ported from `crates/wolf-ui/src/views/app_layout.rs`,
//! `crates/wolf-ui/src/views/settings/layout.rs` (header only),
//! `crates/wolf-ui/src/components/{back_button,action_footer,session_controls}.rs` and the
//! keyboard part of `crates/wolf-ui/src/input/`.
//!
//! # Layout order (and focus order)
//!
//! The header is painted as an absolute layer **after** the body in tree order. Visually it is
//! the top bar; for spatial focus it comes after the screen content, so the first focusable on a
//! freshly opened screen is its first card/button (the Dioxus app autofocuses the same thing),
//! not the header chrome. Arrow-Up from the first row still reaches the header.
//!
//! # Product screens only
//!
//! Chrome is shown for the four real routes ([`has_chrome`]). The debug scenes (`focus-grid`,
//! `primitives`, `images`, `fixtures-dump`) draw their own full-window layouts, exactly as the
//! wave-1 proof scenes expect.

pub mod footer;
pub mod header;
pub mod session;

use rune::{Cx, El, col, el};

use crate::state::{Screen, State};

/// Shell-owned state that is not domain data.
pub struct ShellState {
    /// The "End session?" confirmation is open.
    pub session_dialog: bool,
    /// Control that opened the session dialog; focus returns to it when it closes.
    pub session_opener: Option<String>,
    /// Focus the dialog's confirm action once it has laid out.
    pub session_focus_pending: bool,
    /// The last End session attempt failed; the dialog stays open and the confirm becomes Retry.
    pub session_failed: bool,
    /// A screen change (or the first frame) asked for focus to be resolved once the new layout
    /// exists. Navigation happens before the new elements have rects, so `focus::on_screen_changed`
    /// is applied from the shell's next layout callback instead of inside the handler.
    pub focus_pending: bool,
}

impl Default for ShellState {
    fn default() -> Self {
        // The first frame resolves the app's initial focus, like the Dioxus autofocus card.
        Self {
            session_dialog: false,
            session_opener: None,
            session_focus_pending: false,
            session_failed: false,
            focus_pending: true,
        }
    }
}

/// Whether this screen is a real product route with the app frame around it.
pub fn has_chrome(screen: &Screen) -> bool {
    matches!(
        screen,
        Screen::Profiles | Screen::ProfileApps { .. } | Screen::SettingsImageUpdates
    )
}

/// Whether Back / Escape / gamepad B would do something on this screen.
pub fn can_go_back(s: &State) -> bool {
    s.dialogs.open.is_some()
        || s.shell.session_dialog
        || matches!(
            s.screen,
            Screen::ProfileApps { .. } | Screen::SettingsImageUpdates
        )
}

/// The app frame around a routed screen body: black background, safe-area insets, header,
/// footer. `overlays` (dialogs, the session confirmation) stack between the body and the footer,
/// matching the Dioxus z-order (dialog `z-100`, footer `z-500`). Debug scenes are returned
/// unchanged except for the overlays (they own the whole window and have no footer).
pub fn frame(s: &State, body: El, cx: &mut Cx<State>, overlays: Vec<El>) -> El {
    let palette = crate::theme::palette();
    if !has_chrome(&s.screen) {
        let mut root = el()
            .key("shell/root")
            .w_full()
            .h_full()
            .fill(palette.background)
            .child(body);
        for overlay in overlays {
            root = root.child(overlay);
        }
        return root;
    }

    let safe = cx.safe_area();
    let width = cx.window_size().0;
    let header_height = header::height(&s.screen, width);

    let route_key = content_key(&s.screen);
    let content = col()
        .key(route_key.clone())
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        // The header is an absolute layer, so the body reserves its height here.
        .pt(header_height)
        // A keyed node per screen: switching screens mounts a new content node, and its first
        // layout is where focus exists to be resolved. Navigation happens before the new
        // elements have rects, so this is the only hook that runs late enough.
        .on_layout_tx(move |s: &mut State, _rect: [f32; 4], tx: &mut rune::Tx| {
            // A report can arrive after this route was left (the next screen's commit ran
            // first). Resolving focus for a node that is no longer the route would hand it back
            // to the screen the user just left.
            if content_key(&s.screen) != route_key {
                return;
            }
            if s.shell.focus_pending {
                s.shell.focus_pending = false;
                crate::focus::on_screen_changed(s, tx);
            }
            // The new screen's geometry is laid out now: keep the snapshot equal to it so the
            // next arrow press moves instead of refreshing lazily and coming back empty.
            crate::focus::refresh_on_layout(s, _rect, tx);
        })
        .child(body);

    let mut inner = col()
        .key("shell/inner")
        .w_full()
        .h_full()
        .pt(safe[0])
        .pr(safe[1])
        .pb(safe[2])
        .pl(safe[3])
        .child(content);

    // Painted above the body, after it in tree/focus order, but below dialogs so the scrim dims
    // it exactly like the Dioxus header inside the screen content.
    let header = header::view(s, cx)
        .key("shell/header")
        .absolute(0.0, 0.0)
        .w_full()
        .h(header_height)
        .fill(palette.background);
    inner = inner.child(header);

    // Absolute overlays do not affect the column's layout; they paint after the body and header
    // and before the footer.
    for overlay in overlays {
        inner = inner.child(overlay);
    }

    inner = inner.child(footer::view(s, cx));

    el().key("shell/root")
        .w_full()
        .h_full()
        .fill(rune::Color::BLACK)
        .child(inner)
}

/// Key prefix of a route's content wrapper. The focus system also uses it to tell which screen a
/// layout read belongs to (a read can land one change after the screen changed).
pub(crate) const CONTENT_PREFIX: &str = "shell/content/";

/// The content wrapper's key. Must change with the screen so the per-screen first-layout focus
/// hook fires exactly once on arrival.
pub(crate) fn content_key(screen: &Screen) -> String {
    match screen {
        Screen::Profiles => "shell/content/profiles".to_owned(),
        Screen::ProfileApps { profile_id } => format!("shell/content/apps/{profile_id}"),
        Screen::SettingsImageUpdates => "shell/content/image-updates".to_owned(),
        _ => "shell/content/scene".to_owned(),
    }
}
