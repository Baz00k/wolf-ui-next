//! The top bar: Back, the screen title, the settings entry and the End session control.
//!
//! Port of the header parts of `crates/wolf-ui/src/views/app_layout.rs`,
//! `crates/wolf-ui/src/views/profiles/index.rs` (`ProfilesHeader`),
//! `crates/wolf-ui/src/components/profile_apps.rs` (`AppsHeader`),
//! `crates/wolf-ui/src/views/settings/layout.rs` (`SettingsLayout`),
//! `crates/wolf-ui/src/components/back_button.rs` and
//! `crates/wolf-ui/src/components/session_controls.rs` (icon buttons only — the dialog lives in
//! [`super::session`]).

use rune::{Color, Cx, El, el, row, text};

use crate::state::{Screen, State};
use crate::theme::{bp, palette, radius, type_};
use crate::ui::{Button, ButtonSize, ButtonVariant};

use super::session;

/// Header height for a screen: the Dioxus padding plus the title's line box (the icon buttons
/// are never taller than the heading at these sizes). Returns 0 for screens without chrome.
///
/// Width matters because the title ramps at `sm:`/`md:`: profiles is
/// `text-5xl sm:text-6xl md:text-7xl`, apps/settings `text-4xl sm:text-5xl`.
pub fn height(screen: &Screen, width: f32) -> f32 {
    let title = match screen {
        Screen::Profiles => type_::profile_page_title(width).size,
        Screen::ProfileApps { .. } => type_::section_page_title(width).size,
        Screen::Settings | Screen::SettingsImageUpdates => type_::section_page_title(width).size,
        _ => return 0.0,
    };
    let pad_top = match screen {
        // Dioxus profiles `pt-8 sm:pt-12`.
        Screen::Profiles => bp::at(width, 32.0, 48.0, 48.0, 48.0, 48.0, 48.0),
        // Apps/settings `pt-6 sm:pt-10`.
        _ => bp::at(width, 24.0, 40.0, 40.0, 40.0, 40.0, 40.0),
    };
    let control = 64.0; // ButtonSize::IconLg
    pad_top + title.max(control)
}

/// The header for the current screen.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let width = cx.window_size().0;
    // Dioxus profiles page is `px-6 sm:px-16`; apps and settings are `px-6 sm:px-12`.
    let pad = match &s.screen {
        Screen::Profiles => bp::at(width, 24.0, 64.0, 64.0, 64.0, 64.0, 64.0),
        Screen::ProfileApps { .. } | Screen::Settings | Screen::SettingsImageUpdates => {
            bp::at(width, 24.0, 48.0, 48.0, 48.0, 48.0, 48.0)
        }
        _ => 0.0,
    };
    let gap = bp::at(width, 12.0, 16.0, 16.0, 16.0, 16.0, 16.0); // `gap-3 sm:gap-4`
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
                        .child(session::control(s)),
                )
        }
        Screen::ProfileApps { .. } => row()
            .key("shell/header/row")
            .w_full()
            .h_full()
            .px(pad)
            .items_center()
            .gap(gap)
            .child(back_button())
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
            .child(session::control(s)),
        Screen::Settings | Screen::SettingsImageUpdates => row()
            .key("shell/header/row")
            .w_full()
            .h_full()
            .px(pad)
            .items_center()
            .gap(gap)
            .child(back_button())
            .child(
                text("Settings")
                    .key("shell/title")
                    .font(type_::section_page_title(width))
                    .color(c.foreground),
            ),
        _ => el(),
    }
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
