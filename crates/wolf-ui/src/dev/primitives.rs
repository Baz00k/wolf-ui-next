//! The `primitives-*` headless scenes: focused stills of the toast stack, status alerts and
//! progress, plus every icon.

use rune::{Cx, El, col, el, row, text};

use crate::state::State;
use crate::theme::{palette, space, type_};
use crate::ui::icon::{Icon, icon};
use crate::ui::progress::spinner_keyed;
use crate::ui::toast::ToastKind;
use crate::ui::{
    Button, ButtonSize, ProgressTone, StatusAlertVariant, progress, spinner, status_alert,
};

use super::{DevScreen, show};

const CAPTION: rune::TextStyle = rune::TextStyle::new(14.0, 400.0).lh(24.0);

/// `--scene primitives-toasts`: the toast stack alone. Four toasts prove the corner, 448 pt max
/// width, 12 pt gap and newest-above-oldest order against a 64 pt footer mock.
pub fn showcase_toasts(s: &mut State) {
    show(s, DevScreen::PrimitivesToasts);
    let mut tx = rune::Tx::default();
    s.toasts.push(
        &mut tx,
        ToastKind::Info,
        "Library refreshed",
        Some("12 games available.".into()),
    );
    s.toasts.push(
        &mut tx,
        ToastKind::Success,
        "Profile saved",
        Some("Big Screen is ready to play.".into()),
    );
    s.toasts.push(
        &mut tx,
        ToastKind::Info,
        "Wolf UI image is up to date.",
        None,
    );
    s.toasts.push(
        &mut tx,
        ToastKind::Error,
        "Wolf is offline. Check the server connection and retry.",
        None,
    );
}

/// `--scene primitives-status`: both status-alert severities, each with a heading, message and an
/// action slot, at the alerts' 672 pt width cap.
pub fn showcase_status(s: &mut State) {
    show(s, DevScreen::PrimitivesStatus);
    rune::scene_focus("status/retry", true);
}

/// `--scene primitives-progress`: determinate bars in both tones, their labelled panels, and the
/// spinner, the only indeterminate loading state.
pub fn showcase_progress(s: &mut State) {
    show(s, DevScreen::PrimitivesProgress);
}

/// Shared frame for the single-family proof scenes.
fn scene_root(cx: &mut Cx<State>, title: &str, hint: &str, body: El) -> El {
    let c = palette();
    let (w, h) = cx.window_size();
    col()
        .key("primitives-scene")
        .w_full()
        .h_full()
        .fill(c.background)
        .padding(space::S8)
        .gap(space::S6)
        .child(
            col()
                .key("primitives-scene/header")
                .gap(space::S1)
                .child(
                    text(title)
                        .key("title")
                        .font(type_::DIALOG_TITLE)
                        .color(c.foreground),
                )
                .child(
                    text(hint)
                        .key("hint")
                        .font(CAPTION)
                        .color(c.muted_foreground)
                        .wrap(),
                ),
        )
        .child(body)
        .child(
            text(format!("{}×{}", w.round(), h.round()))
                .key("size")
                .font(CAPTION)
                .color(c.muted_foreground),
        )
}

/// The toast stack over a 64 pt footer mock.
pub fn view_toasts(_s: &State, _cx: &mut Cx<State>) -> El {
    let c = palette();
    col()
        .key("primitives-toasts")
        .w_full()
        .h_full()
        .fill(c.background)
        .child(
            col()
                .key("primitives-scene/header")
                .padding(space::S8)
                .gap(space::S1)
                .child(
                    text("Toast stack")
                        .key("title")
                        .font(type_::DIALOG_TITLE)
                        .color(c.foreground),
                )
                .child(
                    text("Newest above oldest, ending at the footer's top edge.")
                        .key("hint")
                        .font(CAPTION)
                        .color(c.muted_foreground)
                        .wrap(),
                ),
        )
        .child(el().grow(1.0))
        .child(
            row()
                .key("mock-footer")
                .w_full()
                .h(space::S16)
                .padding(space::S4)
                .items_center()
                .fill(c.card)
                .border(1.0, c.border)
                .child(
                    text("Footer mock: toasts end at its top edge.")
                        .key("footer-hint")
                        .font(CAPTION)
                        .color(c.muted_foreground),
                ),
        )
}

pub fn view_status(_s: &State, cx: &mut Cx<State>) -> El {
    let error = status_alert(
        Some("Update settings unavailable".into()),
        "The update settings could not be loaded. Check the server and retry.",
        StatusAlertVariant::Error,
        Some(
            Button::new("Retry")
                .key("status/retry")
                .size(ButtonSize::Lg)
                .on_press(|_: &mut State| {}),
        ),
    );
    let info = status_alert(
        Some("No apps found".into()),
        "Add apps to this Wolf profile before launching a Moonlight session.",
        StatusAlertVariant::Info,
        None,
    );
    let body = row()
        .key("primitives-status/body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_center()
        .justify_center()
        .gap(space::S6)
        .child(alert_slot(error))
        .child(alert_slot(info));
    scene_root(
        cx,
        "Status alerts",
        "Error and info status alerts at their 672 pt width cap.",
        body,
    )
}

fn alert_slot(alert: El) -> El {
    col().grow(1.0).min_w(0.0).max_w(672.0).child(alert)
}

pub fn view_progress(_s: &State, cx: &mut Cx<State>) -> El {
    let c = palette();
    let bare = |value: u8, tone: ProgressTone| {
        row()
            .key(format!("bare-{value}"))
            .w_full()
            .items_center()
            .gap(space::S4)
            .child(
                text(format!("{value}%"))
                    .key("label")
                    .font(rune::TextStyle::new(14.0, 700.0).lh(20.0))
                    .color(c.muted_foreground)
                    .w(56.0),
            )
            .child(progress(value, tone))
    };
    let body = col()
        .key("primitives-progress/body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .max_w(900.0)
        .gap(space::S6)
        .child(
            col()
                .key("bare-bars")
                .w_full()
                .gap(space::S4)
                .child(bare(0, ProgressTone::Primary))
                .child(bare(35, ProgressTone::Primary))
                .child(bare(100, ProgressTone::Primary))
                .child(bare(62, ProgressTone::Warning)),
        )
        .child(
            col()
                .key("spinners")
                .w_full()
                .gap(space::S3)
                .child(
                    text("Spinners — the indeterminate progress state (32 pt default, 2 pt ring, 1 s linear turn)")
                        .key("hint")
                        .font(CAPTION)
                        .color(c.muted_foreground)
                        .wrap(),
                )
                .child(
                    row()
                        .key("spinner-row")
                        .items_center()
                        .gap(space::S6)
                        .child(spinner(20.0, c.foreground))
                        .child(spinner_keyed("spinner-24", 24.0, c.foreground))
                        .child(spinner_keyed("spinner-32", 32.0, c.foreground))
                        .child(spinner_keyed("spinner-36", 36.0, c.muted_foreground)),
                ),
        );
    scene_root(
        cx,
        "Progress",
        "Determinate bars in the primary and warning tones.",
        body,
    )
}

pub fn view_icons(_s: &State, _cx: &mut Cx<State>) -> El {
    let c = palette();
    let mut rows = col().gap(space::S8).w_full();
    for chunk in Icon::ALL.chunks(5) {
        let mut strip = row().w_full().gap(space::S6).items_center();
        for &mark in chunk {
            strip = strip.child(
                col()
                    .grow(1.0)
                    .items_center()
                    .gap(space::S3)
                    .child(
                        row()
                            .items_center()
                            .gap(space::S5)
                            .child(icon(mark, 32.0, c.foreground))
                            .child(icon(mark, 64.0, c.foreground)),
                    )
                    .child(
                        text(format!("{mark:?}"))
                            .key(format!("icons/{mark:?}"))
                            .font(CAPTION)
                            .color(c.muted_foreground),
                    ),
            );
        }
        rows = rows.child(strip);
    }
    col()
        .key("icons-scene")
        .w_full()
        .h_full()
        .fill(c.background)
        .padding(space::S10)
        .gap(space::S8)
        .items_center()
        .justify_center()
        .child(
            text("Wolf UI icons — 32 pt / 64 pt")
                .key("icons/title")
                .font(type_::DIALOG_TITLE)
                .color(c.foreground),
        )
        .child(rows)
}
