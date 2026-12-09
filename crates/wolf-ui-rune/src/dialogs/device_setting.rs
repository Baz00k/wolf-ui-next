//! Picker for one of this device's Wolf settings (controller type, mouse or scroll speed).
//! OWNER: settings agent.
//!
//! One full-width row per choice, a check on the current one (which takes focus when the picker
//! opens). Picking saves through [`crate::domain::device::save_device_choice`] and closes the
//! picker, returning focus to the settings row that opened it. Cancel / B / Escape / mouse Back /
//! a scrim press close it without saving.

use rune::{El, Tx, col};

use crate::domain::device::{DeviceChoice, DeviceSetting};
use crate::state::State;
use crate::theme::{palette, space};
use crate::ui::dialog::{DialogShell, cancel_button};

use super::{RowState, action_row};
use crate::ui::interactive::Confirm;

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

pub(super) fn view(s: &State, setting: DeviceSetting) -> El {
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
                // Every choice row picks its value.
                Confirm::Verb("Select"),
                check(current),
                RowState {
                    autofocus: current,
                    ..RowState::default()
                },
                move |s: &mut State, tx: &mut Tx| pick(s, tx, choice),
            )
            .checked(current),
        );
    }
    let footer = cancel_button("dialog/device/cancel", false).on_press_tx(super::back_press);
    DialogShell::new("dialog", setting.title(), body)
        .description(setting.description())
        .footer(footer)
        .modal(super::back_press)
}

fn pick(s: &mut State, tx: &mut Tx, choice: DeviceChoice) {
    if let Some(grant) = s.domain.permissions.device {
        crate::domain::device::save_device_choice(s, grant, choice);
    }
    super::close(s, tx);
    tx.instant();
}

/// A check mark for the current choice; the same-size blank keeps labels aligned.
fn check(current: bool) -> El {
    let size = 20.0;
    if !current {
        return rune::el().key("check").size(size, size).a11y_hidden();
    }
    rune::el()
        .key("check")
        .size(size, size)
        .a11y_hidden()
        .child(crate::ui::icon::icon(
            crate::ui::icon::Icon::Check,
            size,
            palette().foreground,
        ))
}
