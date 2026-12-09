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
        Screen::SettingsImageUpdates => pad_top + CONTROL + 24.0,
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
        Screen::ProfileApps { .. } | Screen::SettingsImageUpdates => {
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
        Screen::SettingsImageUpdates => row()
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
///
/// Dioxus sizes the icon `h-7 w-7 sm:h-8 sm:w-8` (28 → 32 pt) inside the 64 pt `IconLg` button.
fn settings_button(width: f32) -> El {
    let size = bp::at(width, 28.0, 32.0, 32.0, 32.0, 32.0, 32.0);
    icon_button(
        "shell/settings",
        "Open settings",
        false,
        crate::ui::glyph::heroicon(COG, size, palette().foreground),
        |s: &mut State, tx: &mut rune::Tx| {
            crate::screens::navigate(s, tx, Screen::SettingsImageUpdates);
        },
    )
}

/// `HiCog` (Heroicons solid) path data, copied verbatim from `hi_solid_icons` (20×20 view box,
/// `fill_rule="evenodd"`): the eight-tooth gear with the hub punched out.
const COG: &[&str] = &[
    "M11.4892 3.17094C11.1102 1.60969 8.8898 1.60969 8.51078 3.17094C8.26594 4.17949 7.11045 4.65811 6.22416 4.11809C4.85218 3.28212 3.28212 4.85218 4.11809 6.22416C4.65811 7.11045 4.17949 8.26593 3.17094 8.51078C1.60969 8.8898 1.60969 11.1102 3.17094 11.4892C4.17949 11.7341 4.65811 12.8896 4.11809 13.7758C3.28212 15.1478 4.85218 16.7179 6.22417 15.8819C7.11045 15.3419 8.26594 15.8205 8.51078 16.8291C8.8898 18.3903 11.1102 18.3903 11.4892 16.8291C11.7341 15.8205 12.8896 15.3419 13.7758 15.8819C15.1478 16.7179 16.7179 15.1478 15.8819 13.7758C15.3419 12.8896 15.8205 11.7341 16.8291 11.4892C18.3903 11.1102 18.3903 8.8898 16.8291 8.51078C15.8205 8.26593 15.3419 7.11045 15.8819 6.22416C16.7179 4.85218 15.1478 3.28212 13.7758 4.11809C12.8896 4.65811 11.7341 4.17949 11.4892 3.17094ZM10 13C11.6569 13 13 11.6569 13 10C13 8.34315 11.6569 7 10 7C8.34315 7 7 8.34315 7 10C7 11.6569 8.34315 13 10 13Z",
];

/// A left-pointing chevron with a shaft.
fn back_glyph(color: Color, size: f32) -> El {
    use crate::ui::glyph::bar;
    let (w, h) = (size * 0.46, size * 0.11);
    let arms = bar(
        rune::Shape::new(),
        (size * 0.43, size * 0.37),
        w,
        h,
        -0.66,
        color,
    );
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
