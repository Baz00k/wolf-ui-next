//! The top bar: Back, the screen title, the settings entry and the End session control.
//!
//! Titles keep line height 1 so their ink sits at the top of the box; profiles top-aligns them,
//! the other screens centre them in the 64 pt control row.
//!
//! Below `sm` the header tightens its side padding and gaps, the profiles title drops to the
//! section size, and the apps filter wraps onto its own row under the Back / title / End session
//! row. Titles always truncate, so a narrow window ellipsizes the heading instead of pushing the
//! controls off the right edge.

use rune::{Cx, El, el, row, text};

use crate::audio::Sound;
use crate::state::{Screen, State};
use crate::theme::{bp, palette, type_};
use crate::ui::icon::{self, icon};
use crate::ui::{Button, ButtonSize, ButtonVariant};

/// The header row's 64 pt square control; never scaled.
const CONTROL: f32 = 64.0;

/// The apps filter pill: a 48 pt button row plus 4 pt padding.
const FILTER: f32 = 56.0;

/// Height of the header for a screen.
///
/// Width matters because the padding and the profiles title ramp with the breakpoints, and below
/// `sm` the apps filter gets a second row.
pub fn height(screen: &Screen, width: f32) -> f32 {
    let pad_top = pad_top(screen, width);
    match screen {
        Screen::Profiles => pad_top + profile_title(width).size,
        Screen::ProfileApps { .. } => {
            pad_top
                + CONTROL
                + if filter_wraps(screen, width) {
                    gap(screen, width) + FILTER
                } else {
                    0.0
                }
        }
        Screen::Settings => pad_top + CONTROL + 24.0,
    }
}

/// Top padding, tighter below `sm`.
fn pad_top(screen: &Screen, width: f32) -> f32 {
    match screen {
        Screen::Profiles => bp::at(width, 32.0, 48.0, 48.0, 48.0),
        Screen::ProfileApps { .. } | Screen::Settings => bp::at(width, 24.0, 40.0, 40.0, 40.0),
    }
}

/// Side padding; the settings header follows the edge of the centred settings column.
fn pad(screen: &Screen, width: f32) -> f32 {
    match screen {
        Screen::Profiles => bp::at(width, 16.0, 64.0, 64.0, 64.0),
        Screen::ProfileApps { .. } => bp::at(width, 16.0, 48.0, 48.0, 48.0),
        Screen::Settings => crate::screens::settings::column_left(width),
    }
}

/// Tighter below `sm` so the narrow header gives its controls more room.
fn gap(screen: &Screen, width: f32) -> f32 {
    match screen {
        Screen::Profiles | Screen::ProfileApps { .. } => bp::at(width, 8.0, 16.0, 16.0, 16.0),
        Screen::Settings => bp::at(width, 12.0, 16.0, 16.0, 16.0),
    }
}

/// The profiles heading. Below `sm` it uses the section size, so a phone can still show most of
/// "Who's playing?" instead of ellipsizing nearly all of it.
fn profile_title(width: f32) -> rune::TextStyle {
    if bp::sm(width) {
        type_::profile_page_title(width)
    } else {
        section_title(width)
    }
}

/// Below this width (a portrait phone) the header titles drop to 28 pt so "Who's playing?" and
/// "Applications" fit beside the header buttons instead of ellipsizing.
const PHONE_WIDTH: f32 = 480.0;

/// The section heading, smaller on a portrait phone.
fn section_title(width: f32) -> rune::TextStyle {
    if width < PHONE_WIDTH {
        rune::TextStyle::new(28.0, 700.0)
            .lh(28.0)
            .tracking(-28.0 * 0.025)
    } else {
        type_::section_page_title(width)
    }
}

/// Whether the apps filter needs its own row below the title. On a narrow canvas the Back
/// button, title, filter and End session cannot share one row without pushing a control off
/// screen.
fn filter_wraps(screen: &Screen, width: f32) -> bool {
    matches!(screen, Screen::ProfileApps { .. }) && !bp::sm(width)
}

/// The header for the current screen.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let width = cx.window_size().0;
    let pad = pad(&s.screen, width);
    let gap = gap(&s.screen, width);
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
                        .font(profile_title(width))
                        .color(c.foreground)
                        .truncate(),
                )
                .child(
                    row()
                        .key("shell/header/right")
                        .grow(1.0)
                        .items_center()
                        .justify_end()
                        .child(session_button(s, width)),
                )
        }
        Screen::ProfileApps { .. } => {
            // The Available / A-Z segment lives in the header beside the session control. The
            // body below is only the grid, so the title is never drawn twice and the grid gets
            // the whole body height. Below `sm` the filter wraps under the title row.
            let top = row()
                .w_full()
                .px(pad)
                .items_center()
                .gap(gap)
                .child(back_button(width))
                .child(
                    text("Applications")
                        .key("shell/title")
                        .font(section_title(width))
                        .color(c.foreground)
                        .truncate(),
                )
                .child(el().key("shell/header/spacer").grow(1.0));
            if filter_wraps(&s.screen, width) {
                let top = top.key("shell/header/top").child(session_button(s, width));
                // `top` already carries the side padding; the filter row gets the same.
                rune::col()
                    .key("shell/header/row")
                    .w_full()
                    .h_full()
                    .pt(pad_top(&s.screen, width))
                    .gap(gap)
                    .child(top)
                    .child(
                        row()
                            .key("shell/header/filter")
                            .w_full()
                            .px(pad)
                            .justify_end()
                            .child(crate::screens::apps::filter_control(s)),
                    )
            } else {
                top.key("shell/header/row")
                    .h_full()
                    .pt(pad_top(&s.screen, width))
                    .child(crate::screens::apps::filter_control(s))
                    .child(session_button(s, width))
            }
        }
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
    }
}

/// The shared header control, styled so the header looks, focuses and hovers exactly like every
/// other button.
fn icon_button(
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

/// Goes back one level; the arrow is 28 → 32 pt by breakpoint.
fn back_button(width: f32) -> El {
    let size = bp::at(width, 28.0, 32.0, 32.0, 32.0);
    icon_button(
        "shell/back",
        "Back",
        false,
        Sound::Back,
        icon(&icon::ARROW_LEFT, size, palette().foreground),
        |s: &mut State, tx: &mut rune::Tx| {
            crate::screens::on_back(s, tx);
        },
    )
}

/// The app-level settings entry on the profiles screen; the cog is 28 → 32 pt by breakpoint.
fn settings_button(width: f32) -> El {
    let size = bp::at(width, 28.0, 32.0, 32.0, 32.0);
    icon_button(
        "shell/settings",
        "Open settings",
        false,
        Sound::Select,
        icon(&icon::COG_6_TOOTH, size, palette().foreground),
        |s: &mut State, tx: &mut rune::Tx| {
            crate::screens::navigate(s, tx, Screen::Settings);
        },
    )
}

/// The logout icon button shown on the profiles and apps headers; the icon is 28 → 32 pt by
/// breakpoint.
fn session_button(s: &State, width: f32) -> El {
    let size = bp::at(width, 28.0, 32.0, 32.0, 32.0);
    icon_button(
        "shell/session",
        "End session",
        s.domain.stopping_session,
        Sound::Select,
        icon(
            &icon::ARROW_RIGHT_START_ON_RECTANGLE,
            size,
            palette().foreground,
        ),
        |s: &mut State, tx: &mut rune::Tx| {
            crate::dialogs::open(s, tx, crate::dialogs::Dialog::EndSession { failed: false });
        },
    )
}

#[cfg(test)]
mod tests {
    use rune::{Env, Runtime};

    use super::*;
    use crate::dev::fixtures;

    fn profiles_state() -> State {
        let mut s = State::default();
        fixtures::fill(&mut s);
        s.screen = Screen::Profiles;
        s
    }

    fn apps_state() -> State {
        let mut s = State::default();
        fixtures::fill(&mut s);
        s.screen = Screen::ProfileApps {
            profile_id: fixtures::STRESS_PROFILE_ID.to_owned(),
        };
        s
    }

    fn runtime_at(state: State, size: (f32, f32)) -> Runtime<State> {
        let mut rt = Runtime::new(state, crate::root_view, size, Env::new(true, 1.0));
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
        rt
    }

    /// Every header control puts its whole layout rect inside the window.
    fn assert_controls_on_screen(rt: &Runtime<State>, size: (f32, f32), keys: &[&str]) {
        for key in keys {
            let element = rt
                .elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("{key}: header control missing"));
            let [x, y, w, h] = element.rect;
            assert!(
                x >= -0.5 && x + w <= size.0 + 0.5,
                "{key}: horizontally off screen at {}x{}: rect {:?}",
                size.0,
                size.1,
                element.rect
            );
            assert!(
                y >= -0.5 && y + h <= size.1 + 0.5,
                "{key}: vertically off screen at {}x{}: rect {:?}",
                size.0,
                size.1,
                element.rect
            );
            assert!(w > 0.0 && h > 0.0, "{key}: collapsed to {:?}", element.rect);
        }
    }

    #[test]
    fn profiles_header_controls_stay_on_screen_on_a_portrait_phone() {
        let size = (412.0, 915.0);
        let rt = runtime_at(profiles_state(), size);
        assert_controls_on_screen(
            &rt,
            size,
            &["shell/settings", "shell/title", "shell/session"],
        );
    }

    #[test]
    fn apps_header_controls_stay_on_screen_on_a_portrait_phone() {
        let size = (412.0, 915.0);
        let rt = runtime_at(apps_state(), size);
        assert_controls_on_screen(
            &rt,
            size,
            &[
                "shell/back",
                "shell/title",
                "apps/filter/available",
                "apps/filter/alphabetical",
                "shell/session",
            ],
        );
    }

    /// The footer's hints also fit a portrait phone: the bar keeps only Back and the focused
    /// action rather than pushing a hint past the left edge.
    #[test]
    fn footer_hints_stay_on_screen_on_a_portrait_phone() {
        let size = (412.0, 915.0);
        let rt = runtime_at(apps_state(), size);
        let hints: Vec<String> = rt
            .elements()
            .into_iter()
            .filter_map(|e| e.key)
            .filter(|key| key.starts_with("shell/footer/"))
            .collect();
        assert!(
            hints.len() >= 2,
            "the footer still shows Back and the action: {hints:?}"
        );
        let keys: Vec<&str> = hints.iter().map(String::as_str).collect();
        assert_controls_on_screen(&rt, size, &keys);
    }

    #[test]
    fn headers_keep_their_tv_layout_at_1080p() {
        let size = (1920.0, 1080.0);
        let profiles = runtime_at(profiles_state(), size);
        assert_controls_on_screen(
            &profiles,
            size,
            &["shell/settings", "shell/title", "shell/session"],
        );
        let apps = runtime_at(apps_state(), size);
        assert_controls_on_screen(
            &apps,
            size,
            &[
                "shell/back",
                "shell/title",
                "apps/filter/available",
                "apps/filter/alphabetical",
                "shell/session",
            ],
        );
    }

    #[test]
    fn clicking_the_header_back_button_requests_one_back() {
        let state = State {
            screen: Screen::ProfileApps {
                profile_id: "profile".to_owned(),
            },
            ..State::default()
        };
        let mut rt = Runtime::new(state, super::view, (1000.0, 300.0), Env::new(true, 1.0));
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
