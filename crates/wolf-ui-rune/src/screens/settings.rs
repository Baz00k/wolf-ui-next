//! Settings index. OWNER: settings agent.
//!
//! Port of `crates/wolf-ui/src/views/settings/{index,layout}.rs`. The Dioxus app's settings
//! index immediately redirects to Image Updates, and its layout lists exactly one category in a
//! sidebar. Here the index is the category list itself (`settings/<entry>` keys) and selecting
//! "Image Updates" navigates to [`crate::screens::image_updates`]. The shell owns the app chrome
//! (back button + "Settings" heading); this file owns the page body.
//!
//! The sidebar from `layout.rs` is deliberately not repeated: with one category it would either
//! duplicate this list or be a focus dead end before the page's actual controls.

use rune::{Cx, El, Tx, col, row, text};

use crate::state::{Screen, State};
use crate::theme::{palette, radius, space, type_};
use crate::ui;

/// Stable focus key for the one category the Dioxus settings layout shows.
pub const IMAGE_UPDATES_ENTRY: &str = "settings/image-updates";

/// Screen-local state kept on `State::settings`.
#[derive(Default)]
pub struct SettingsState {
    /// The shell has entered the image updates page at least once (diagnostics/test seam).
    pub image_updates_entered: bool,
}

/// The settings index: every category the Dioxus layout lists, as a 10-foot menu row.
pub fn view(_s: &State, _cx: &mut Cx<State>) -> El {
    let c = palette();

    col()
        .key("settings/index")
        .w_full()
        .h_full()
        .fill(c.background)
        .padding(space::S8)
        .gap(space::S6)
        .items_center()
        .justify_center()
        .child(
            col()
                .key("settings/menu")
                .w_full()
                .max_w(760.0)
                .gap(space::S3)
                .child(nav_item()),
        )
}

/// One settings category row. Shared by the index and (future) settings sub-pages.
pub fn nav_item() -> El {
    let c = palette();
    let label = "Image Updates";

    let content = row()
        .key("settings/menu/item/content")
        .w_full()
        .items_center()
        .gap(space::S4)
        .child(
            col()
                .key("settings/menu/item/text")
                .grow(1.0)
                .min_w(0.0)
                .gap(space::S1)
                .child(
                    text(label)
                        .key("label")
                        .font(type_::BUTTON_XL)
                        .color(c.foreground)
                        .truncate(),
                )
                .child(
                    text("Wolf UI image updates")
                        .key("hint")
                        .font(type_::BODY_SM)
                        .color(c.muted_foreground)
                        .truncate(),
                ),
        )
        .child(
            text(">")
                .key("chevron")
                .font(type_::BUTTON_XL)
                .color(c.muted_foreground),
        );

    ui::focusable_tx(
        IMAGE_UPDATES_ENTRY,
        label,
        |s: &mut State, tx: &mut Tx| {
            crate::screens::navigate(s, tx, Screen::SettingsImageUpdates);
        },
        content,
    )
    .w_full()
    .min_h(88.0)
    .px(space::S6)
    .py(space::S5)
    .radius(radius::XL)
    .fill(c.card)
    .border(2.0, c.border)
}

/// Entering the settings index: nothing to load (the categories are static).
pub fn on_enter(_s: &mut State, _tx: &mut Tx) {}

/// `--scene settings`: the fixture app's settings index, focus on the only category.
pub fn scene_settings(s: &mut State) {
    crate::fixtures::fill(s);
    s.screen = Screen::Settings;
    s.focus.seed(IMAGE_UPDATES_ENTRY);
    rune::scene_focus(IMAGE_UPDATES_ENTRY, true);
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;

    #[test]
    fn selecting_image_updates_changes_the_screen() {
        let mut rt = Runtime::new(State::default(), view, (800.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let entry = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(IMAGE_UPDATES_ENTRY))
            .expect("image updates entry");
        assert!(entry.focusable, "the settings entry must be focusable");
        assert_eq!(entry.role, "button");
        assert_eq!(entry.label.as_deref(), Some("Image Updates"));

        rt.click(IMAGE_UPDATES_ENTRY);
        assert_eq!(rt.state.screen, Screen::SettingsImageUpdates);
    }
}
