//! The `primitives` headless scene: every shared primitive in one frame, including a focused and
//! a hovered button, a focused card, a dialog, every toast kind, progress, badges and the numpad.
//!
//! Snapshot with:
//! `scripts/run.sh --snap out.png --scene primitives --size 1280x720`

use rune::{Cx, El, col, el, row, text};

use crate::state::{Screen, State};
use crate::theme::{palette, radius, space, type_};

use super::{
    BadgeVariant, Button, ButtonSize, ButtonVariant, ProgressTone, StatusAlertVariant, ToastKind,
    badge, card_trigger, dialog_panel, numpad, progress, progress_panel, skeleton_line, spinner,
    status_alert,
};

/// Scene setup: switch the router to the showcase, seed one toast of each kind and place focus
/// and hover so both states are visible in a single still.
pub fn showcase(s: &mut State) {
    s.screen = Screen::Primitives;
    s.toasts.clear();
    s.toasts.push(
        ToastKind::Info,
        "Library refreshed",
        Some("12 games available.".into()),
    );
    s.toasts.push(
        ToastKind::Success,
        "Profile saved",
        Some("Big Screen is ready to play.".into()),
    );
    s.toasts.push(
        ToastKind::Error,
        "Wolf is offline",
        Some("Check the server connection and retry.".into()),
    );
    rune::scene_hover("showcase-button-hover");
    rune::scene_focus("showcase-card-focus", true);
}

/// Focus-on-a-button variant of [`showcase`]: the focused control here is the button, so proof
/// shows the button ring and the card ring in separate stills (one focus system, one target).
pub fn showcase_button(s: &mut State) {
    s.screen = Screen::Primitives;
    s.toasts.clear();
    s.toasts
        .push(ToastKind::Info, "Saved", Some("Settings updated.".into()));
    s.toasts.push(
        ToastKind::Error,
        "Wolf is offline",
        Some("Retry in a moment.".into()),
    );
    rune::scene_hover("showcase-card-1");
    rune::scene_focus("showcase-button-focus", true);
}

/// [`showcase`] without the toast layer, so progress, alerts and the spinner are unobstructed
/// in proof stills.
pub fn showcase_plain(s: &mut State) {
    s.screen = Screen::Primitives;
    s.toasts.clear();
    rune::scene_hover("showcase-button-hover");
    rune::scene_focus("showcase-card-focus", true);
}

pub fn view(_s: &State, cx: &mut Cx<State>) -> El {
    let c = palette();
    let (w, h) = cx.window_size();
    col()
        .key("showcase")
        .w_full()
        .h_full()
        .fill(c.background)
        .padding(space::S8)
        .gap(space::S4)
        .child(
            row()
                .key("showcase-header")
                .w_full()
                .items_center()
                .gap(space::S3)
                .child(
                    text("Wolf UI primitives")
                        .key("showcase-title")
                        .font(type_::DIALOG_TITLE)
                        .color(c.foreground),
                )
                .child(badge(BadgeVariant::Success, "Theme"))
                .child(badge(
                    BadgeVariant::Neutral,
                    format!("{}×{}", w.round(), h.round()),
                ))
                .child(badge(
                    BadgeVariant::Neutral,
                    format!("scale {:.2}", crate::theme::scale_for_width(w)),
                )),
        )
        .child(
            row()
                .key("showcase-main")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .gap(space::S6)
                .items_start()
                .child(left_column())
                .child(right_column()),
        )
}

fn left_column() -> El {
    col()
        .key("showcase-left")
        .grow(1.0)
        .min_w(0.0)
        .gap(space::S4)
        .child(
            row()
                .key("showcase-buttons")
                .w_full()
                .gap(space::S3)
                .items_center()
                .child(
                    Button::new("Focused")
                        .key("showcase-button-focus")
                        .size(ButtonSize::Lg)
                        .on_press(|_: &mut State| {}),
                )
                .child(
                    Button::new("Hovered")
                        .key("showcase-button-hover")
                        .variant(ButtonVariant::Secondary)
                        .size(ButtonSize::Lg)
                        .on_press(|_: &mut State| {}),
                )
                .child(
                    Button::new("Outline")
                        .key("showcase-button-outline")
                        .variant(ButtonVariant::Outline)
                        .size(ButtonSize::Lg)
                        .on_press(|_: &mut State| {}),
                )
                .child(
                    Button::new("Delete")
                        .key("showcase-button-destructive")
                        .variant(ButtonVariant::Destructive)
                        .size(ButtonSize::Lg)
                        .on_press(|_: &mut State| {}),
                )
                .child(
                    Button::new("Disabled")
                        .key("showcase-button-disabled")
                        .variant(ButtonVariant::Ghost)
                        .size(ButtonSize::Lg)
                        .disabled(true)
                        .build(),
                ),
        )
        .child(
            row()
                .key("showcase-badges")
                .w_full()
                .gap(space::S2)
                .items_center()
                .child(badge(BadgeVariant::Neutral, "Online"))
                .child(badge(BadgeVariant::Success, "Ready"))
                .child(badge(BadgeVariant::Warning, "Update"))
                .child(badge(BadgeVariant::Overlay, "HDR")),
        )
        .child(
            row()
                .key("showcase-cards")
                .w_full()
                .gap(space::S5)
                .items_start()
                .child(card("showcase-card-1", "Hades II", 0))
                .child(card("showcase-card-focus", "Elden Ring", 1))
                .child(card("showcase-card-3", "Celeste", 2)),
        )
        .child(progress_panel(
            "Installing image…",
            62,
            ProgressTone::Primary,
        ))
        .child(status_alert(
            Some("Connection lost".into()),
            "Wolf UI will retry automatically. You can also pick another profile.",
            StatusAlertVariant::Error,
            None,
        ))
}

fn right_column() -> El {
    let c = palette();
    col()
        .key("showcase-right")
        .w(380.0)
        .gap(space::S4)
        .child(
            el().key("showcase-dialog")
                .radius(radius::R2XL)
                .child(dialog_panel(
                    "showcase-panel",
                    "Enter PIN",
                    Some("4-digit profile PIN".into()),
                    |_: &mut State| {},
                    col()
                        .key("pin-display")
                        .w_full()
                        .h(56.0)
                        .center()
                        .radius(radius::LG)
                        .fill(c.background)
                        .border(2.0, c.input)
                        .child(
                            text("• • • •")
                                .key("pin-dots")
                                .font(type_::NUMPAD)
                                .color(c.foreground),
                        ),
                    None,
                )),
        )
        .child(
            el().key("showcase-numpad")
                .w_full()
                .radius(radius::XL)
                .fill(c.card)
                .border(2.0, c.border)
                .padding(space::S4)
                .child(numpad(
                    "showcase-pin",
                    |_: &mut State, _| {},
                    |_: &mut State| {},
                    |_: &mut State| {},
                )),
        )
        .child(progress(90, ProgressTone::Primary))
        .child(
            row()
                .key("showcase-loading")
                .w_full()
                .gap(space::S4)
                .items_center()
                .padding(space::S2)
                .child(spinner(24.0, c.muted_foreground))
                .child(
                    col()
                        .key("loading-lines")
                        .grow(1.0)
                        .gap(space::S2)
                        .child(skeleton_line(10.0))
                        .child(skeleton_line(10.0)),
                ),
        )
}

fn card(key: &str, title: &str, hue: usize) -> El {
    let c = palette();
    let top = match hue {
        0 => rune::oklch(0.32, 0.06, 264.0),
        1 => rune::oklch(0.34, 0.07, 30.0),
        _ => rune::oklch(0.30, 0.05, 180.0),
    };
    let bottom = rune::oklch(0.12, 0.01, 264.0);
    el().key(format!("{key}-cell")).w(150.0).child(card_trigger(
        key,
        format!("Launch {title}"),
        |_: &mut State| {},
        col()
            .key("poster")
            .w_full()
            .h_full()
            .justify_end()
            .padding(space::S3)
            .radius(radius::XL)
            .fill(c.card)
            .gradient(top, bottom)
            .child(
                text(title)
                    .key("poster-title")
                    .font(type_::BODY)
                    .color(c.foreground)
                    .truncate(),
            ),
    ))
}
