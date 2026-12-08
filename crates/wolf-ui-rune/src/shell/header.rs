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

use rune::{Color, Cx, El, el, row, text};

use crate::state::{Screen, State};
use crate::theme::{bp, focus, motion, palette, radius, type_};

use super::session;

/// Dioxus `ButtonSize::IconLg`: a 64 pt square. The header controls are never scaled.
const CONTROL: f32 = 64.0;

/// Height of the header for a screen. Returns 0 for screens without chrome.
///
/// Width matters because the padding and the profiles title ramp at `sm:`/`md:`.
pub fn height(screen: &Screen, width: f32) -> f32 {
    let pad_top = pad_top(screen, width);
    match screen {
        Screen::Profiles => pad_top + type_::profile_page_title(width).size,
        Screen::ProfileApps { .. } => pad_top + CONTROL,
        Screen::Settings | Screen::SettingsImageUpdates => pad_top + CONTROL + 24.0,
        _ => 0.0,
    }
}

/// Dioxus profiles `pt-8 sm:pt-12`; apps/settings `pt-6 sm:pt-10`.
fn pad_top(screen: &Screen, width: f32) -> f32 {
    match screen {
        Screen::Profiles => bp::at(width, 32.0, 48.0, 48.0, 48.0, 48.0, 48.0),
        _ => bp::at(width, 24.0, 40.0, 40.0, 40.0, 40.0, 40.0),
    }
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
                        .child(session::control(s)),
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
            .pt(pad_top(&s.screen, width))
            .pb(24.0)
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

/// The shared header control: Dioxus `Button { size: IconLg }` — a 64 pt rounded square, a
/// `border-input` hairline, `rounded-lg` corners and the app's text-style focus ring.
///
/// The primitive `Button` draws icon sizes as circles, which is wrong for these three controls,
/// so the header (and the End session control it shares) builds its own.
pub(super) fn icon_button(
    key: &'static str,
    label: &'static str,
    disabled: bool,
    content: El,
    on_press: impl Fn(&mut State, &mut rune::Tx) + 'static,
) -> El {
    let c = palette();
    let mut b = el()
        .key(key)
        .role("button")
        .label(label)
        .focusable(!disabled)
        .focus_on_press()
        .press_on_return()
        .motion(motion::STATE)
        .size(CONTROL, CONTROL)
        .center()
        .radius(radius::LG)
        .border(crate::theme::border::HAIRLINE, c.input)
        .fill(rune::Color::TRANSPARENT)
        .hover_fill(c.accent)
        .press_fill(c.accent)
        .hover_border(c.foreground)
        .focus_ring(focus::WIDTH, focus::OFFSET, c.ring)
        .press_scale(0.97)
        .on_press_tx(on_press)
        .child(content);
    if disabled {
        b = b.disabled(true).layer_opacity(0.5);
    }
    b
}

/// `HiArrowLeft` in the Dioxus header: an outline icon button that goes back one level.
fn back_button() -> El {
    icon_button(
        "shell/back",
        "Back",
        false,
        back_glyph(palette().foreground, 32.0),
        |s: &mut State, tx: &mut rune::Tx| {
            if crate::screens::on_back(s, tx) {
                crate::audio::play(s, crate::audio::Sound::Back);
            }
        },
    )
}

/// `HiCog` in the Dioxus header: the app-level settings entry on the profiles screen.
fn settings_button(_s: &State) -> El {
    icon_button(
        "shell/settings",
        "Open settings",
        false,
        sliders_glyph(palette().foreground, 26.0),
        |s: &mut State, tx: &mut rune::Tx| {
            crate::screens::navigate(s, tx, Screen::SettingsImageUpdates);
        },
    )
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
    use crate::ui::glyph::bar;
    let (w, h) = (size * 0.46, size * 0.11);
    let arms = bar(rune::Shape::new(), (size * 0.43, size * 0.37), w, h, -0.66, color);
    let arms = bar(arms, (size * 0.43, size * 0.63), w, h, 0.66, color);
    el().size(size, size)
        .a11y_hidden()
        .child(
            el().key("shaft")
                .absolute(size * 0.52 - size * 0.27, size * 0.5 - h * 0.5)
                .size(size * 0.54, h)
                .radius(h * 0.5)
                .fill(color),
        )
        .child(crate::ui::glyph::layer("arms", size, arms))
}
