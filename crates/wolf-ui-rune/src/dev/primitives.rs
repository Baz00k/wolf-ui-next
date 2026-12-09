//! The `primitives*` headless scenes: every shared primitive in one frame plus focused stills
//! for each feedback/loading family (toasts, status alerts, skeletons, progress/spinners).
//!
//! Snapshot with:
//! `scripts/run.sh --snap out.png --scene primitives --size 1920x1080`

use rune::{Cx, El, col, el, row, text};

use crate::state::State;
use crate::theme::{palette, radius, space, type_};
use crate::ui::badge::{COMPACT, badge};
use crate::ui::dialog::DialogShell;
use crate::ui::icon::{Icon, icon};
use crate::ui::progress::spinner_keyed;
use crate::ui::toast::ToastKind;
use crate::ui::{
    BadgeVariant, Button, ButtonSize, ButtonVariant, ProgressTone, StatusAlertVariant,
    card_trigger, numpad, progress, pulse, skeleton_still, spinner, status_alert,
};

use super::{DevScreen, show};

/// `text-sm leading-6`: the showcase's captions.
const CAPTION: rune::TextStyle = rune::TextStyle::new(14.0, 400.0).lh(24.0);

/// Scene setup: switch the router to the showcase, seed one toast of each kind and place focus
/// and hover so both states are visible in a single still.
pub fn showcase(s: &mut State) {
    show(s, DevScreen::Primitives);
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
    show(s, DevScreen::Primitives);
    let mut tx = rune::Tx::default();
    s.toasts.push(
        &mut tx,
        ToastKind::Info,
        "Saved",
        Some("Settings updated.".into()),
    );
    s.toasts.push(
        &mut tx,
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
    show(s, DevScreen::Primitives);
    rune::scene_hover("showcase-button-hover");
    rune::scene_focus("showcase-card-focus", true);
}

/// `--scene primitives-toasts`: the Dioxus toast stack alone. Four toasts prove the corner,
/// 448 pt max width, 12 pt gap and newest-above-oldest order against a 64 pt footer mock
/// (`bottom-16`).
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

/// `--scene primitives-status`: both Dioxus status-alert severities, each with a heading,
/// message and an action slot, at the Dioxus `max-w-2xl` width.
pub fn showcase_status(s: &mut State) {
    show(s, DevScreen::PrimitivesStatus);
    rune::scene_focus("status/retry", true);
}

/// `--scene primitives-skeletons`: the Dioxus loading skeletons (three persona cards, one app
/// card) at their real sizes, so the pulse and the reserved caption row are provable.
pub fn showcase_skeletons(s: &mut State) {
    show(s, DevScreen::PrimitivesSkeletons);
}

/// `--scene primitives-progress`: determinate bars in both tones, their labelled panels, and
/// the spinner (Dioxus's only indeterminate loading state).
pub fn showcase_progress(s: &mut State) {
    show(s, DevScreen::PrimitivesProgress);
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
                .child(badge(BadgeVariant::Success, None, "Theme", COMPACT))
                .child(badge(
                    BadgeVariant::Neutral,
                    None,
                    format!("{}×{}", w.round(), h.round()),
                    COMPACT,
                ))
                .child(badge(
                    BadgeVariant::Neutral,
                    None,
                    format!("scale {:.2}", cx.env().scale),
                    COMPACT,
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

/// `--scene primitives-toasts`: the toast stack over a 64 pt footer mock, showing the corner,
/// width cap, gap and newest-above-oldest order.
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
                    text("Dioxus ToastViewport: fixed inset-x-4 bottom-16 z-1000, flex-col-reverse, items-center, gap-3, w-[min(28rem,100vw-2rem)], rounded-lg, border, px-4 py-3, text-sm font-semibold leading-6")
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
                    text("footer mock — toasts end exactly at its top edge (bottom-16)")
                        .key("footer-hint")
                        .font(CAPTION)
                        .color(c.muted_foreground),
                ),
        )
}

/// `--scene primitives-status`: both status-alert severities at the Dioxus width.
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
        "Dioxus StatusAlert: max-w-2xl (672 pt), rounded-xl, border, px-8 py-8, gap-4, centered text; error = destructive/40 border + destructive/10 fill + destructive-foreground heading",
        body,
    )
}

fn alert_slot(alert: El) -> El {
    col().grow(1.0).min_w(0.0).max_w(672.0).child(alert)
}

/// `--scene primitives-skeletons`: Dioxus persona and app card placeholders at real sizes.
pub fn view_skeletons(_s: &State, cx: &mut Cx<State>) -> El {
    let body = row()
        .key("primitives-skeletons/body")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .items_start()
        .justify_center()
        .gap(space::S6)
        .children((0..3).map(persona_skeleton))
        .child(app_skeleton());
    scene_root(
        cx,
        "Loading skeletons",
        "Dioxus: animate-pulse 2 s (1 → 0.5 → 1) on bg-muted, rounded-md; persona avatar 176 round, label 160×40; app poster aspect 3/4 with 20+28 badge placeholders and a 144 icon placeholder",
        body,
    )
}

fn persona_skeleton(index: usize) -> El {
    let c = palette();
    el().key(format!("persona-skeleton-{index}"))
        .w(288.0)
        .aspect_ratio(0.75)
        .radius(radius::XL)
        .border(2.0, c.border)
        .fill(c.card)
        .child(
            col()
                .key("persona")
                .w_full()
                .h_full()
                .items_center()
                .child(
                    col()
                        .key("persona-media")
                        .w_full()
                        .grow(1.0)
                        .min_h(0.0)
                        .items_center()
                        .justify_center()
                        .pt(space::S16)
                        .child(
                            skeleton_block(crate::images::AVATAR, crate::images::AVATAR)
                                .radius(radius::FULL)
                                .mb(space::S6),
                        ),
                )
                .child(
                    col()
                        .key("persona-label")
                        .w_full()
                        .items_center()
                        .px(space::S6)
                        .pb(space::S12)
                        .child(skeleton_block(160.0, 40.0).radius(radius::MD)),
                ),
        )
}

fn app_skeleton() -> El {
    let c = palette();
    col()
        .key("app-skeleton")
        .w(288.0)
        .child(
            el().key("app-skeleton/poster")
                .w_full()
                .aspect_ratio(0.75)
                .radius(radius::XL)
                .layer_opacity(0.7)
                .child(
                    skeleton_block(288.0, 384.0)
                        .radius(radius::XL)
                        .border(1.0, c.border)
                        .child(
                            row()
                                .key("app-skeleton/badges")
                                .absolute(space::S6, space::S6)
                                .w(288.0 - space::S6 * 2.0)
                                .items_start()
                                .justify_between()
                                .gap(space::S3)
                                .child(skeleton_block(64.0, 20.0).radius(radius::FULL))
                                .child(skeleton_block(112.0, 28.0).radius(radius::FULL)),
                        )
                        .child(
                            col()
                                .key("app-skeleton/icon")
                                .absolute(0.0, 0.0)
                                .w_full()
                                .h_full()
                                .items_center()
                                .justify_center()
                                .child(skeleton_block(144.0, 144.0).radius(radius::XL)),
                        ),
                ),
        )
        // Dioxus reserves the 36 pt caption row so loaded cards don't shift the grid.
        .child(el().key("app-skeleton/caption").h(36.0))
}

/// `--scene primitives-progress`: determinate bars and panels in both tones, plus the spinner.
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
                    text("Spinners — Dioxus has no indeterminate progress bar; this is its indeterminate state (32 pt default, 2 pt ring, 1 s linear turn)")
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
        "Dioxus Progress: h-1.5 (6 pt) rounded-full bg-background/80, filled h-full bg-primary (warning: bg-yellow-300), transition width 300 ms",
        body,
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
                .child(badge(BadgeVariant::Neutral, None, "Online", COMPACT))
                .child(badge(BadgeVariant::Success, None, "Ready", COMPACT))
                .child(badge(BadgeVariant::Warning, None, "Update", COMPACT))
                .child(badge(BadgeVariant::Overlay, None, "HDR", COMPACT)),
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
            // `rounded-2xl`.
            el().key("showcase-dialog").radius(14.4).child(
                DialogShell::<State>::new(
                    "showcase-panel",
                    "Enter PIN",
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
                )
                .description("4-digit profile PIN")
                .panel(),
            ),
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
                        .child(pulse(skeleton_still(1.0, 10.0).w_full()))
                        .child(pulse(skeleton_still(1.0, 10.0).w_full())),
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
        |_: &mut State, _: &mut rune::Tx| {},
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

/// `--scene icons`: every [`Icon`] at 32 and 64 pt on the app background, five to a row. The
/// 64 pt still is the flat "TV at a glance" check; the 32 pt one is what the header and dialog
/// rows actually use.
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

/// A pulsing placeholder block, as the product's loading skeletons draw them.
fn skeleton_block(width: f32, height: f32) -> El {
    pulse(skeleton_still(width, height))
}
