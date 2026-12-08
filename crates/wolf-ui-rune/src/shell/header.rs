//! The top bar: Back, the screen title, the settings entry and the End session control.
//!
//! Port of the header parts of `crates/wolf-ui/src/views/app_layout.rs`,
//! `crates/wolf-ui/src/views/profiles/index.rs` (`ProfilesHeader`),
//! `crates/wolf-ui/src/components/profile_apps.rs` (`AppsHeader`),
//! `crates/wolf-ui/src/views/settings/layout.rs` (`SettingsLayout`),
//! `crates/wolf-ui/src/components/back_button.rs` and
//! `crates/wolf-ui/src/components/session_controls.rs` (icon buttons only — the dialog lives in
//! [`super::session`]).

use rune::{Color, Cx, El, TextStyle, el, row, text};

use crate::state::{Screen, State};
use crate::theme::{palette, radius};
use crate::ui::{Button, ButtonSize, ButtonVariant};

use super::session;

/// Header height for a screen: the icon buttons plus the title plus the Dioxus padding.
/// Returns 0 for screens without chrome.
pub fn height(screen: &Screen, scale: f32) -> f32 {
    let (pad_top, pad_bottom, title) = match screen {
        Screen::Profiles => (40.0, 16.0, 60.0),
        // No bottom padding below the apps title: Dioxus's apps header has none, and every
        // point here comes straight out of the card grid's height.
        Screen::ProfileApps { .. } => (40.0, 0.0, 48.0),
        Screen::Settings | Screen::SettingsImageUpdates => (40.0, 16.0, 48.0),
        _ => return 0.0,
    };
    let control = 64.0; // ButtonSize::IconLg
    (pad_top + pad_bottom) * scale + (title * scale * 1.1).max(control)
}

/// The header for the current screen.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let scale = crate::theme::scale(cx);
    let pad = 48.0 * scale; // Dioxus `sm:px-12`.
    let c = palette();

    match &s.screen {
        Screen::Profiles => {
            let mut left = row().key("shell/header/left").grow(1.0).items_center();
            if s.domain.settings_enabled {
                left = left.child(settings_button(s));
            }
            row()
                .key("shell/header/row")
                .w_full()
                .h_full()
                .px(pad)
                .items_center()
                .gap(16.0 * scale)
                .child(left)
                .child(
                    text("Who's playing?")
                        .key("shell/title")
                        .font(title_style(60.0 * scale))
                        .color(c.foreground),
                )
                .child(
                    row()
                        .key("shell/header/right")
                        .grow(1.0)
                        .items_center()
                        .justify_end()
                        .child(session::control(s)),
                )
        }
        Screen::ProfileApps { .. } => row()
            .key("shell/header/row")
            .w_full()
            .h_full()
            .px(pad)
            .items_center()
            .gap(16.0 * scale)
            .child(back_button())
            .child(
                text("Applications")
                    .key("shell/title")
                    .font(title_style(48.0 * scale))
                    .color(c.foreground),
            )
            .child(el().key("shell/header/spacer").grow(1.0))
            // Dioxus keeps the Available / A-Z segment in the apps page header, beside the
            // session control. The body below it is only the grid, so "Applications" is never
            // drawn twice and the grid gets the whole body height.
            .child(crate::screens::apps::filter_control(s))
            .child(session::control(s)),
        Screen::Settings | Screen::SettingsImageUpdates => row()
            .key("shell/header/row")
            .w_full()
            .h_full()
            .px(pad)
            .items_center()
            .gap(16.0 * scale)
            .child(back_button())
            .child(
                text("Settings")
                    .key("shell/title")
                    .font(title_style(48.0 * scale))
                    .color(c.foreground),
            ),
        _ => el(),
    }
}

fn title_style(size: f32) -> TextStyle {
    TextStyle::new(size, 700.0).tracking(-size * 0.025)
}

/// `HiArrowLeft` in the Dioxus header: an outline icon button that goes back one level.
fn back_button() -> El {
    Button::new("Back")
        .key("shell/back")
        .action_label("Back")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::IconLg)
        .content(back_glyph(palette().foreground, 26.0))
        .on_press_tx(|s: &mut State, tx: &mut rune::Tx| {
            if crate::screens::on_back(s, tx) {
                crate::audio::play(s, crate::audio::Sound::Back);
            }
        })
}

/// `HiCog` in the Dioxus header: the app-level settings entry on the profiles screen.
fn settings_button(_s: &State) -> El {
    Button::new("Settings")
        .key("shell/settings")
        .action_label("Open settings")
        .variant(ButtonVariant::Outline)
        .size(ButtonSize::IconLg)
        .content(sliders_glyph(palette().foreground, 26.0))
        .on_press_tx(|s: &mut State, tx: &mut rune::Tx| {
            crate::screens::navigate(s, tx, Screen::SettingsImageUpdates);
        })
}

/// Three sliders. Drawn from elements so it needs no icon font, and reads at couch distance.
fn sliders_glyph(color: Color, size: f32) -> El {
    let track = size * 0.78;
    let knob = size * 0.24;
    let mut glyph = el().size(size, size).a11y_hidden();
    for (index, (y, x)) in [0.26f32, 0.5, 0.74]
        .iter()
        .zip([0.62f32, 0.34, 0.52])
        .enumerate()
    {
        let track_y = size * y;
        glyph = glyph
            .child(
                el().key(format!("track-{index}"))
                    .absolute((size - track) * 0.5, track_y - 1.0)
                    .size(track, 2.0)
                    .radius(1.0)
                    .fill(color),
            )
            .child(
                el().key(format!("knob-{index}"))
                    .absolute(size * x - knob * 0.5, track_y - knob * 0.5)
                    .size(knob, knob)
                    .radius(radius::FULL)
                    .fill(color),
            );
    }
    glyph
}

/// A left-pointing chevron with a shaft.
fn back_glyph(color: Color, size: f32) -> El {
    let bar = |name: &'static str, x: f32, y: f32, w: f32, h: f32, angle: f32| {
        el().key(name)
            .absolute(x - w * 0.5, y - h * 0.5)
            .size(w, h)
            .radius(h * 0.5)
            .fill(color)
            .rotate(angle)
    };
    el().size(size, size)
        .a11y_hidden()
        .child(bar(
            "shaft",
            size * 0.52,
            size * 0.5,
            size * 0.54,
            size * 0.11,
            0.0,
        ))
        .child(bar(
            "arm-top",
            size * 0.43,
            size * 0.37,
            size * 0.46,
            size * 0.11,
            -0.66,
        ))
        .child(bar(
            "arm-bottom",
            size * 0.43,
            size * 0.63,
            size * 0.46,
            size * 0.11,
            0.66,
        ))
}
