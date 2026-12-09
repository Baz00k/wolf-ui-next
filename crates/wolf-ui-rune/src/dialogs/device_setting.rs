//! Picker for one of this device's Wolf settings (controller type, mouse or scroll speed).
//! OWNER: settings agent.
//!
//! One full-width row per choice, a check on the current one (which takes focus when the picker
//! opens). Picking saves through [`crate::domain::device::save_device_choice`] and closes the
//! picker, returning focus to the settings row that opened it. Cancel / B / Escape / mouse Back /
//! a scrim press close it without saving.

use rune::{Cx, El, Tx, col};

use crate::domain::device::{DeviceChoice, DeviceSetting};
use crate::state::State;
use crate::theme::{palette, space};
use crate::ui::dialog::{WIDTH_LG, cancel_button, dialog_with_footer_sized};

use super::action_row;

/// Focus key of one choice row.
pub fn choice_key(choice: DeviceChoice) -> String {
    format!("dialog/device/{}/{}", choice.setting().id(), choice.id())
}

/// The row the picker opens on: the current value, else the first choice.
pub fn first_focus_key(s: &State, setting: DeviceSetting) -> String {
    let choices = setting.choices();
    let current = s
        .domain
        .device
        .streaming()
        .and_then(|state| choices.iter().copied().find(|c| c.is_current(&state.saved)));
    choice_key(current.unwrap_or(choices[0]))
}

pub(super) fn view(s: &State, _cx: &mut Cx<State>, setting: DeviceSetting) -> El {
    let Some(state) = s.domain.device.streaming() else {
        return super::unavailable(
            setting.title(),
            "This device's settings are not available right now.",
        );
    };
    let mut body = col().key("dialog-device-choices").w_full().gap(space::S2);
    for choice in setting.choices() {
        let current = choice.is_current(&state.saved);
        let label = choice.picker_label();
        body = body.child(
            action_row(
                choice_key(choice),
                &label,
                check(current),
                false,
                false,
                current,
                move |s: &mut State, tx: &mut Tx| pick(s, tx, choice),
            )
            .checked(current),
        );
    }
    dialog_with_footer_sized(
        "dialog",
        setting.title(),
        Some(setting.description().to_string()),
        WIDTH_LG,
        [space::S4, space::S4],
        |s: &mut State, _tx: &mut Tx| super::dismiss(s),
        body,
        Some(cancel_button("dialog/device/cancel", false, super::dismiss)),
    )
}

fn pick(s: &mut State, tx: &mut Tx, choice: DeviceChoice) {
    crate::domain::device::save_device_choice(s, choice);
    super::close(s, tx);
    tx.instant();
}

/// A check mark for the current choice; the same-size blank keeps labels aligned.
fn check(current: bool) -> El {
    let size = 20.0;
    if !current {
        return rune::el().key("check").size(size, size).a11y_hidden();
    }
    let color = palette().foreground;
    let shape = rune::Shape::new()
        .line([4.0, 10.5], [8.0, 14.5], 2.5, rune::LineCap::Round, color)
        .line([8.0, 14.5], [16.0, 5.5], 2.5, rune::LineCap::Round, color);
    rune::el()
        .key("check")
        .size(size, size)
        .a11y_hidden()
        .child(crate::ui::glyph::layer("strokes", size, shape))
}
