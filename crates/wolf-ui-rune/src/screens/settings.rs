//! Settings layout: the sidebar of sections and the content pane it frames.
//! OWNER: settings agent.
//!
//! Port of `crates/wolf-ui/src/views/settings/layout.rs`. Dioxus has no settings index page:
//! `/settings` immediately replaces itself with `/settings/image-updates` (`views/settings/index.rs`)
//! and the profiles cog pushes `/settings/image-updates` directly, so entering settings always
//! lands on the one section inside this layout. [`crate::screens::image_updates`] therefore draws
//! its page through [`layout`]; there is no separate Rune settings screen and Back leaves settings
//! in one step, exactly like popping the Dioxus route.
//!
//! Focus is the shared geometric system: Left/Right moves between the sidebar and the content,
//! Back (shell) leaves settings. Dioxus autofocuses the selected sidebar item
//! (`SettingsNavItem`'s `autofocus: selected`), so entering settings focuses
//! [`IMAGE_UPDATES_ENTRY`], not the page action.

use rune::{Cx, El, ScrollSpec, Tx, col, row, text};

use crate::state::{Screen, State};
use crate::theme::{palette, radius, space, type_};
use crate::ui;

/// Stable focus key for the one category the Dioxus settings layout lists.
pub const IMAGE_UPDATES_ENTRY: &str = "settings/image-updates";

/// The sidebar label, verbatim from Dioxus `SettingsCategory::label`.
pub const IMAGE_UPDATES_LABEL: &str = "Image Updates";

/// Screen-local state kept on `State::settings`.
#[derive(Default)]
pub struct SettingsState {
    /// The shell has entered the image updates page at least once (diagnostics/test seam).
    pub image_updates_entered: bool,
    /// Focus to resolve on the next layout: the screen's autofocus control (Dioxus
    /// `autofocus`). `None` falls back to the shared remembered/first-focusable rule.
    pub entry_focus: Option<String>,
    /// The entry focus above was already resolved for this visit.
    pub focus_resolved: bool,
}

impl SettingsState {
    /// Ask for `key` to take focus once this screen has a laid-out frame.
    pub fn focus_on_entry(&mut self, key: impl Into<String>) {
        self.entry_focus = Some(key.into());
        self.focus_resolved = false;
    }

    /// Scenes resolve focus themselves (`focus.seed` + `rune::scene_focus`).
    pub fn focus_handled(&mut self) {
        self.entry_focus = None;
        self.focus_resolved = true;
    }
}

/// Entering settings: the selected sidebar section is the autofocus target, like the Dioxus
/// `SettingsNavItem`'s `autofocus: selected`. Both Dioxus settings routes mount this layout, so
/// there is no other entry point.
pub fn on_enter(s: &mut State, _tx: &mut Tx) {
    s.settings.focus_on_entry(IMAGE_UPDATES_ENTRY);
}

/// The settings layout around `content`: Dioxus `SettingsLayout` minus its header (the app shell
/// draws that).
///
/// Dioxus classes:
/// `flex h-full min-h-0 flex-col bg-background px-6 pt-6 sm:px-12 sm:pt-10` (page),
/// `flex min-h-0 flex-1 flex-col gap-4 sm:flex-row sm:gap-6` (body),
/// `shrink-0 rounded-xl border border-border bg-card p-2 mb-4 sm:w-72` (sidebar) and
/// `min-h-0 flex-1 overflow-y-auto scroll-py-4 pb-6 scrollbar-hide` (content pane).
pub fn layout(_s: &State, cx: &mut Cx<State>, content: El) -> El {
    let c = palette();
    let scale = crate::theme::scale(cx);
    let wide = cx.window_size().0 >= 1280.0;

    // `sm:px-12` / `px-6`, `sm:gap-6` / `gap-4`.
    let px = if wide { 48.0 } else { 24.0 } * scale;
    let gap = if wide { space::S6 } else { space::S4 } * scale;

    // `sm:w-72` (18rem) on a row, full width above the content on a narrow window.
    let sidebar_width = if wide { Some(288.0 * scale) } else { None };

    let pane = col()
        .key("settings/content")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec::default())
        // `scroll-py-4` and `pb-6`.
        .scroll_margin(space::S4 * scale)
        .pb(space::S6 * scale)
        .child(content);

    let mut body = if wide { row() } else { col() };
    body = body
        .key("settings/body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .gap(gap)
        .child(sidebar(scale, sidebar_width))
        .child(pane);

    col()
        .key("settings/screen")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .fill(c.background)
        .px(px)
        .on_layout_tx(boot)
        .child(body)
}

/// First laid-out frame: focus the requested control, else the shared resolved focus.
fn boot(s: &mut State, rect: [f32; 4], tx: &mut Tx) {
    // A layout report can arrive after this route was left; a stale boot must not move the next
    // screen's focus.
    if s.screen != Screen::SettingsImageUpdates || s.settings.focus_resolved {
        return;
    }
    s.settings.focus_resolved = true;
    match s.settings.entry_focus.take() {
        Some(key) => crate::focus::focus_key(s, tx, key),
        None => crate::focus::on_screen_changed(s, tx),
    }
    crate::focus::refresh_on_layout(s, rect, tx);
}

/// `nav` card of section buttons: `rounded-xl border border-border bg-card p-2 mb-4 sm:w-72`.
///
/// The row's default cross-axis stretch gives the sidebar the body height minus its `mb-4`
/// bottom margin, exactly like the Dioxus flex row (`x=48–335`, ending 16 pt above the footer).
fn sidebar(scale: f32, width: Option<f32>) -> El {
    let c = palette();
    let mut nav = col()
        .key("settings/sidebar")
        .padding(space::S2 * scale)
        // `mb-4`, with the body's stretch supplying the height.
        .mb(space::S4 * scale)
        .radius(radius::XL)
        .border(1.0, c.border)
        .fill(c.card);
    nav = match width {
        Some(width) => nav.w(width),
        None => nav.w_full(),
    };
    nav.child(nav_item(scale))
}

/// One sidebar section button: the active section is Dioxus `ButtonVariant::Default` (solid
/// primary), and a focused solid button turns into `focus-visible:bg-primary/90`. That 90 %
/// primary over the card is the #e2e2e2-ish fill the Dioxus screenshot shows, not plain primary.
fn nav_item(scale: f32) -> El {
    let c = palette();

    let content = row()
        .key("settings/image-updates/label")
        .w_full()
        .items_center()
        .child(
            text(IMAGE_UPDATES_LABEL)
                .key("text")
                .font(type_::BUTTON_XL)
                .color(c.primary_foreground)
                .truncate(),
        );

    ui::focusable_tx(
        IMAGE_UPDATES_ENTRY,
        IMAGE_UPDATES_LABEL,
        |s: &mut State, tx: &mut Tx| {
            crate::screens::navigate(s, tx, Screen::SettingsImageUpdates);
        },
        content,
    )
    .w_full()
    // `h-16 px-8` (`ButtonSize::Xl`) and `justify-start`.
    .h(64.0 * scale)
    .px(space::S8 * scale)
    .radius(radius::LG)
    .fill(c.primary)
    // `focus-visible:bg-primary/90` = 90 % primary over the card. Rune paints `focus_fill` over
    // the element, so the equivalent overlay is the card colour at 10 %: 0.9·250 + 0.1·7 = 226.
    .focus_fill(c.card.alpha(0.1))
    .border(1.0, rune::Color::TRANSPARENT)
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;
    use crate::focus::NavDirection;

    fn fixture_state(screen: Screen) -> State {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        s.domain.pulls = crate::domain::ImagePullsState::default();
        s.screen = screen;
        s.settings.focus_handled();
        s
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..12 {
            rt.frame(0.016);
        }
    }

    fn focused(rt: &Runtime<State>) -> Option<String> {
        rt.elements()
            .into_iter()
            .find(|e| e.focused)
            .and_then(|e| e.key)
    }

    #[test]
    fn sidebar_lists_the_image_updates_section() {
        let mut rt = Runtime::new(
            fixture_state(Screen::SettingsImageUpdates),
            crate::screens::view,
            (1280.0, 720.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);

        let entry = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(IMAGE_UPDATES_ENTRY))
            .expect("sidebar entry");
        assert!(entry.focusable, "the sidebar section must be focusable");
        assert_eq!(entry.role, "button");
        assert_eq!(entry.label.as_deref(), Some(IMAGE_UPDATES_LABEL));

        for e in rt.elements() {
            assert_ne!(
                e.text.as_deref(),
                Some("App images"),
                "Rune invented an App images section; Dioxus has none"
            );
        }
    }

    #[test]
    fn right_and_left_move_between_the_sidebar_and_content() {
        let mut rt = Runtime::new(
            fixture_state(Screen::SettingsImageUpdates),
            crate::screens::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);
        rt.update(|s, tx| crate::focus::focus_key(s, tx, IMAGE_UPDATES_ENTRY));
        settle(&mut rt);
        assert_eq!(rt.state.focus.current(), Some(IMAGE_UPDATES_ENTRY));

        rt.update(|s, tx| {
            assert!(
                crate::focus::move_focus(s, tx, NavDirection::Right),
                "Right leaves the sidebar"
            );
        });
        settle(&mut rt);
        assert_eq!(
            rt.state.focus.current(),
            Some(crate::screens::image_updates::UPDATE_KEY),
            "Right from the sidebar lands on the section's Update action"
        );

        rt.update(|s, tx| {
            assert!(
                crate::focus::move_focus(s, tx, NavDirection::Left),
                "Left returns to the sidebar"
            );
        });
        settle(&mut rt);
        assert_eq!(
            rt.state.focus.current(),
            Some(IMAGE_UPDATES_ENTRY),
            "Left from the content returns to the sidebar"
        );
    }

    #[test]
    fn sidebar_stretches_to_the_body_minus_its_bottom_margin() {
        let mut rt = Runtime::new(
            fixture_state(Screen::SettingsImageUpdates),
            crate::screens::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);
        let rect = |key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("{key} missing"))
                .rect
        };
        let sidebar = rect("settings/sidebar");
        let pane = rect("settings/content");
        assert_eq!(sidebar[2], 288.0, "sm:w-72");
        assert_eq!(sidebar[1], pane[1], "the sidebar starts at the body top");
        assert!(
            (sidebar[1] + sidebar[3] + space::S4 - (pane[1] + pane[3])).abs() < 0.5,
            "the sidebar ends mb-4 above the body (Dioxus sidebar bottom border at y=1007): \
             sidebar {sidebar:?}, pane {pane:?}"
        );
    }

    #[test]
    fn entering_settings_lands_on_the_image_updates_page() {
        let mut rt = Runtime::new(
            fixture_state(Screen::Profiles),
            crate::screens::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);

        rt.update(|s, tx| crate::screens::navigate(s, tx, Screen::SettingsImageUpdates));
        settle(&mut rt);

        assert_eq!(
            rt.state.screen,
            Screen::SettingsImageUpdates,
            "Dioxus pushes /settings/image-updates directly: there is no settings index"
        );
        assert_eq!(
            focused(&rt).as_deref(),
            Some(IMAGE_UPDATES_ENTRY),
            "the selected sidebar item is the Dioxus autofocus target"
        );

        // Spend focus in the content, leave, and come back: Dioxus remounts the route and its
        // autofocus runs again, so the sidebar item wins over the remembered page action.
        rt.update(|s, tx| {
            crate::focus::focus_key(s, tx, crate::screens::image_updates::UPDATE_KEY);
        });
        settle(&mut rt);
        rt.update(|s, tx| assert!(crate::screens::on_back(s, tx)));
        settle(&mut rt);
        assert_eq!(rt.state.screen, Screen::Profiles);

        rt.update(|s, tx| crate::screens::navigate(s, tx, Screen::SettingsImageUpdates));
        settle(&mut rt);
        assert_eq!(
            focused(&rt).as_deref(),
            Some(IMAGE_UPDATES_ENTRY),
            "re-entering settings autofocuses the sidebar item again"
        );
    }

    #[test]
    fn back_leaves_settings_in_one_step() {
        let mut rt = Runtime::new(
            fixture_state(Screen::SettingsImageUpdates),
            crate::screens::view,
            (1280.0, 720.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);

        rt.update(|s, tx| assert!(crate::screens::on_back(s, tx)));
        settle(&mut rt);
        assert_eq!(
            rt.state.screen,
            Screen::Profiles,
            "Dioxus pushes /settings/image-updates from the profiles cog, so Back pops to Profiles"
        );
    }
}
