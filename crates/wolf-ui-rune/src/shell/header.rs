//! The top bar: Back, the screen title, the settings entry and the End session control.
//!
//! Port of the header parts of `crates/wolf-ui/src/views/app_layout.rs`,
//! `crates/wolf-ui/src/views/profiles/index.rs` (`ProfilesHeader`),
//! `crates/wolf-ui/src/components/profile_apps.rs` (`AppsHeader`),
//! `crates/wolf-ui/src/views/settings/layout.rs` (`SettingsLayout`),
//! `crates/wolf-ui/src/components/back_button.rs` and
//! `crates/wolf-ui/src/components/session_controls.rs` (icon buttons only — the dialog lives in
//! [`super::session`]).
//!
//! Sizes come straight from the Dioxus classes at 1920×1080:
//! - profiles: `pt-12` (48) + the `text-7xl` line box (72) = 120;
//! - apps: `pt-10` (40) + the 64 pt icon-button row = 104 (`pt-6` stays in the apps body);
//! - settings: `pt-10` (40) + 64 pt row + header `pb-6` (24) = 128.
//!
//! The titles are top-aligned (profiles `items-start`) or centred in the 64 pt row, and their
//! line height matches the Dioxus `line-height: 1` so the ink lands where the browser puts it.

use rune::{Cx, El, el, row, text};

use crate::audio::Sound;
use crate::state::{Screen, State};
use crate::theme::{bp, palette, type_};
use crate::ui::icon::{Icon, icon};
use crate::ui::{Button, ButtonSize, ButtonVariant};

use super::session;

/// Dioxus `ButtonSize::IconLg`: a 64 pt square (the header row's height). Never scaled.
const CONTROL: f32 = 64.0;

/// Height of the header for a screen. Returns 0 for screens without chrome.
///
/// Width matters because the padding and the profiles title ramp at `sm:`/`md:`.
pub fn height(screen: &Screen, width: f32) -> f32 {
    let pad_top = pad_top(screen, width);
    match screen {
        Screen::Profiles => pad_top + type_::profile_page_title(width).size,
        Screen::ProfileApps { .. } => pad_top + CONTROL,
        Screen::Settings => pad_top + CONTROL + 24.0,
        _ => 0.0,
    }
}

/// Dioxus profiles `pt-8 sm:pt-12`; apps/settings `pt-6 sm:pt-10`.
fn pad_top(screen: &Screen, width: f32) -> f32 {
    match screen {
        Screen::Profiles => bp::at(width, 32.0, 48.0, 48.0, 48.0),
        _ => bp::at(width, 24.0, 40.0, 40.0, 40.0),
    }
}

/// The header for the current screen.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let width = cx.window_size().0;
    // Dioxus profiles page is `px-6 sm:px-16`; apps and settings are `px-6 sm:px-12`.
    let pad = match &s.screen {
        Screen::Profiles => bp::at(width, 24.0, 64.0, 64.0, 64.0),
        Screen::ProfileApps { .. } => bp::at(width, 24.0, 48.0, 48.0, 48.0),
        // On the edge of the centred settings column (48 pt where the column is full width).
        Screen::Settings => crate::screens::settings::column_left(width),
        _ => 0.0,
    };
    let gap = bp::at(width, 12.0, 16.0, 16.0, 16.0); // `gap-3 sm:gap-4`
    let c = palette();

    match &s.screen {
        Screen::Profiles => {
            let mut left = row().key("shell/header/left").grow(1.0).items_center();
            if s.domain.permissions.any() {
                left = left.child(settings_button(width));
            }
            row()
                .key("shell/header/row")
                .w_full()
                .h_full()
                .px(pad)
                .pt(pad_top(&s.screen, width))
                .items_start()
                .gap(gap)
                .child(left)
                .child(
                    text("Who's playing?")
                        .key("shell/title")
                        .font(type_::profile_page_title(width))
                        .color(c.foreground),
                )
                .child(
                    row()
                        .key("shell/header/right")
                        .grow(1.0)
                        .items_center()
                        .justify_end()
                        .child(session::control(s, width)),
                )
        }
        Screen::ProfileApps { .. } => row()
            .key("shell/header/row")
            .w_full()
            .h_full()
            .px(pad)
            .pt(pad_top(&s.screen, width))
            .items_center()
            .gap(gap)
            .child(back_button(width))
            .child(
                text("Applications")
                    .key("shell/title")
                    .font(type_::section_page_title(width))
                    .color(c.foreground),
            )
            .child(el().key("shell/header/spacer").grow(1.0))
            // Dioxus keeps the Available / A-Z segment in the apps page header, beside the
            // session control. The body below it is only the grid, so "Applications" is never
            // drawn twice and the grid gets the whole body height.
            .child(crate::screens::apps::filter_control(s))
            .child(session::control(s, width)),
        Screen::Settings => row()
            .key("shell/header/row")
            .w_full()
            .h_full()
            .px(pad)
            .pt(pad_top(&s.screen, width))
            .pb(24.0)
            .items_center()
            .gap(gap)
            .child(back_button(width))
            .child(
                text("Settings")
                    .key("shell/title")
                    .font(type_::section_page_title(width))
                    .color(c.foreground),
            ),
        _ => el(),
    }
}

/// The shared header control: Dioxus `Button { variant: Outline, size: IconLg }` — a 64 pt
/// rounded square with a `border-input` hairline. It is the shared [`crate::ui::Button`], so the
/// header looks, focuses and hovers exactly like every other button.
pub(super) fn icon_button(
    key: &'static str,
    label: &'static str,
    disabled: bool,
    sound: Sound,
    content: El,
    on_press: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    Button::new(label)
        .key(key)
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::IconLg)
        .disabled(disabled)
        .sound(sound)
        .content(content)
        .on_press_tx(on_press)
}

/// `HiArrowLeft` in the Dioxus header: the outline-styled icon button that goes back one level.
///
/// Dioxus sizes it `h-7 w-7 sm:h-8 sm:w-8` (28 → 32 pt) inside the 64 pt `IconLg` button.
fn back_button(width: f32) -> El {
    let size = bp::at(width, 28.0, 32.0, 32.0, 32.0);
    icon_button(
        "shell/back",
        "Back",
        false,
        Sound::Back,
        icon(Icon::ArrowLeft, size, palette().foreground),
        |s: &mut State, tx: &mut rune::Tx| {
            crate::screens::on_back(s, tx);
        },
    )
}

/// `HiCog` in the Dioxus header: the app-level settings entry on the profiles screen.
///
/// Dioxus sizes the icon `h-7 w-7 sm:h-8 sm:w-8` (28 → 32 pt) inside the 64 pt `IconLg` button.
fn settings_button(width: f32) -> El {
    let size = bp::at(width, 28.0, 32.0, 32.0, 32.0);
    icon_button(
        "shell/settings",
        "Open settings",
        false,
        Sound::Select,
        icon(Icon::Cog, size, palette().foreground),
        |s: &mut State, tx: &mut rune::Tx| {
            crate::screens::navigate(s, tx, Screen::Settings);
        },
    )
}

#[cfg(test)]
mod tests {
    use rune::{Cx, El, Env, Runtime};

    use super::*;

    fn view(s: &State, cx: &mut Cx<State>) -> El {
        super::view(s, cx)
    }

    #[test]
    fn clicking_the_header_back_button_requests_one_back() {
        let state = State {
            screen: Screen::ProfileApps {
                profile_id: "profile".to_owned(),
            },
            ..State::default()
        };
        let mut rt = Runtime::new(state, view, (1000.0, 300.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let (x, y) = rt.find("shell/back").expect("back button");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);

        assert_eq!(
            rt.state.audio.take_requested(),
            vec![Sound::Back],
            "a pointer back is a Back blip"
        );
        assert_eq!(rt.state.screen, Screen::Profiles);
    }
}
