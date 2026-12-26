use rune::{Env, Key, Runtime};

use super::*;
use crate::domain::device::{ControllerSetting, ControllerType, DeviceChoice, Speed, SpeedPreset};
use crate::input::Action;
use crate::permissions::{Capability, Permissions};
use crate::screens::image_updates::UPDATE_KEY;
use crate::test_support::{
    TV, app_runtime, element, find, fixture_state, focus_on, focused, key as press, navigate, pad,
    settle, shows_text,
};

fn open_settings(rt: &mut Runtime<State>) {
    navigate(rt, Screen::Settings);
    assert_eq!(rt.state.screen, Screen::Settings);
}

fn controller() -> String {
    device_key(DeviceSetting::Controller)
}

fn fixture_pair_key() -> String {
    pair_key(&crate::dev::fixtures::pair_requests()[0])
}

/// Whatever the answer about devices waiting to pair, it lands without moving the page.
#[test]
fn the_pairing_row_never_moves_the_section_below() {
    type Change = (&'static str, fn(&mut State));
    let changes: [Change; 4] = [
        ("pairing it", |s| {
            let request = crate::dev::fixtures::pair_requests().remove(0);
            s.domain.pairing.submitting = Some(request.secret);
        }),
        ("loading", |s| s.domain.pairing.requests.data.set_loading()),
        ("nobody waiting", |s| {
            s.domain.pairing.requests.data.set_ready(Vec::new());
        }),
        ("failed", |s| {
            let error = crate::domain::pairing::LOAD_ERROR;
            s.domain.pairing.requests.data.set_failed(error);
        }),
    ];
    // A portrait phone wraps the longer help text, so only there does the row still grow.
    for size in [TV, (1280.0, 720.0)] {
        let mut rt = app_runtime(size, fixture_state);
        open_settings(&mut rt);
        // The section's height, not the page position: a small screen scrolls.
        let height = |rt: &Runtime<State>| element(rt, "settings/pairing").rect[3];
        let one_waiting = height(&rt);
        for (state, change) in changes {
            rt.update(move |s, _| change(s));
            settle(&mut rt);
            assert_eq!(height(&rt), one_waiting, "{state} at {size:?}");
        }
    }
}

/// Every visit starts on the first row, even after the last one was left from further down.
#[test]
fn settings_always_open_on_their_first_row() {
    let mut rt = app_runtime(TV, fixture_state);
    for _ in 0..2 {
        open_settings(&mut rt);
        assert_eq!(focused(&rt), Some(controller()));
        focus_on(&mut rt, SOUNDS_KEY);
        press(&mut rt, Key::Escape);
        assert_eq!(rt.state.screen, Screen::Profiles);
    }
}

#[test]
fn entering_without_device_settings_focuses_interface_sounds() {
    let mut rt = app_runtime(TV, || {
        let mut s = fixture_state();
        s.domain.session_id = Err("WOLF_SESSION_ID is not set.".into());
        s.domain.device = Default::default();
        s
    });
    open_settings(&mut rt);
    assert_eq!(
        rt.state.domain.device.data,
        Loadable::Ready(Device::NotStreaming),
        "no session id: the page knows at once, no request"
    );
    assert_eq!(focused(&rt).as_deref(), Some(SOUNDS_KEY));
    assert!(
        shows_text(&rt, NOT_STREAMING),
        "the device section says why it is empty"
    );
}

#[test]
fn dpad_walks_one_column_without_traps_or_wrapping() {
    let mut rt = app_runtime(TV, fixture_state);
    open_settings(&mut rt);
    let order = [
        controller(),
        device_key(DeviceSetting::Mouse),
        device_key(DeviceSetting::Scroll),
        SOUNDS_KEY.to_string(),
        fixture_pair_key(),
        UPDATE_KEY.to_string(),
    ];
    assert_eq!(focused(&rt).as_deref(), Some(order[0].as_str()));
    for next in &order[1..] {
        press(&mut rt, Key::Down);
        assert_eq!(focused(&rt).as_deref(), Some(next.as_str()), "Down");
    }
    press(&mut rt, Key::Down);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(UPDATE_KEY),
        "Down on the last row stays put (no wrap)"
    );
    press(&mut rt, Key::Right);
    assert_eq!(
        focused(&rt).as_deref(),
        Some(UPDATE_KEY),
        "Right has no target in a single column"
    );
    for prev in order[..order.len() - 1].iter().rev() {
        press(&mut rt, Key::Up);
        assert_eq!(focused(&rt).as_deref(), Some(prev.as_str()), "Up");
    }
    press(&mut rt, Key::Up);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("shell/back"),
        "Up from the first row reaches the header Back button"
    );
    press(&mut rt, Key::Down);
    assert_eq!(focused(&rt), Some(controller()), "and Down comes back");
    // Left has no row to go to; the shared engine's region fallback takes it to the header
    // Back button, as on every other screen. Never anywhere else, never a trap.
    press(&mut rt, Key::Left);
    assert_eq!(focused(&rt).as_deref(), Some("shell/back"));
}

#[test]
fn a_device_row_opens_its_picker_and_back_closes_only_the_picker() {
    let mut rt = app_runtime(TV, fixture_state);
    open_settings(&mut rt);
    press(&mut rt, Key::Enter);
    assert_eq!(
        rt.state.dialogs.open,
        Some(Dialog::DeviceSetting {
            setting: DeviceSetting::Controller
        })
    );
    assert_eq!(
        focused(&rt).as_deref(),
        Some("dialog/device/controller/automatic"),
        "the picker opens on the current value"
    );
    let current = element(&rt, "dialog/device/controller/automatic");
    assert_eq!(current.label.as_deref(), Some("Automatic"));

    press(&mut rt, Key::Down);
    assert_eq!(
        focused(&rt).as_deref(),
        Some("dialog/device/controller/xbox")
    );
    press(&mut rt, Key::Escape);
    assert!(rt.state.dialogs.open.is_none(), "Back closes the picker");
    assert_eq!(rt.state.screen, Screen::Settings, "and only the picker");
    assert_eq!(
        focused(&rt),
        Some(controller()),
        "focus returns to the row that opened it"
    );
    assert_eq!(
        rt.state.domain.device.streaming().unwrap().saved.controller,
        ControllerSetting::Uniform(ControllerType::Automatic),
        "cancelling saves nothing"
    );
}

#[test]
fn picking_a_value_saves_it_and_a_failed_save_puts_it_back() {
    let app = crate::app(crate::spec(TV, || {
        let mut s = fixture_state();
        s.screen = Screen::Settings;
        s
    }));
    let handle = app.handle();
    // A real API with no Wolf behind it: the save request fails like an unreachable Wolf.
    let mut rt = app
        .on_ready(move |_| {
            let api = crate::api::Api::start(handle.clone());
            handle.update(move |s, _| s.api = Some(api));
        })
        .headless_runtime_with_on_ready(TV, Env::new(true, 1.0));
    settle(&mut rt);
    focus_on(&mut rt, device_key(DeviceSetting::Controller));

    press(&mut rt, Key::Enter);
    focus_on(&mut rt, "dialog/device/controller/playstation");
    press(&mut rt, Key::Enter);
    assert!(rt.state.dialogs.open.is_none(), "picking closes the picker");
    assert_eq!(
        focused(&rt),
        Some(controller()),
        "focus is back on the row that opened the picker"
    );

    // No Wolf: the save fails, the old value comes back.
    wait_for_save(&mut rt);
    let state = rt.state.domain.device.streaming().unwrap();
    assert_eq!(
        state.saved.controller,
        ControllerSetting::Uniform(ControllerType::Automatic),
        "a failed save restores the old value"
    );
    assert!(
        rt.state
            .toasts
            .messages()
            .iter()
            .any(|toast| toast.title == "Couldn't save controller type. Try again."),
        "and says so"
    );

    // The optimistic half, checked synchronously (the reply cannot land mid-update).
    rt.update(|s, tx| {
        let grant = s.domain.permissions.device.unwrap();
        crate::domain::device::save_device_choice(
            s,
            grant,
            DeviceChoice::Mouse(SpeedPreset::Faster),
        );
        let state = s.domain.device.streaming().unwrap();
        assert_eq!(
            state.saved.mouse,
            Speed::Preset(SpeedPreset::Faster),
            "the row shows the new value at once"
        );
        assert_eq!(state.saving, Some(DeviceSetting::Mouse));
        open_picker(s, tx, DeviceSetting::Scroll);
        assert!(
            s.dialogs.open.is_none(),
            "no picker opens while a save for this device is in flight"
        );
    });
    wait_for_save(&mut rt);
    assert_eq!(
        rt.state.domain.device.streaming().unwrap().saved.mouse,
        Speed::Preset(SpeedPreset::Default)
    );
}

fn wait_for_save(rt: &mut Runtime<State>) {
    for _ in 0..600 {
        rt.frame(0.016);
        if rt.state.domain.device.streaming().unwrap().saving.is_none() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    panic!("the save never finished");
}

#[test]
fn a_saved_value_this_session_is_not_using_says_when_it_applies() {
    let mut s = State::default();
    crate::dev::scenes::settings::changed(&mut s);
    let mut rt = Runtime::new(s, crate::root_view, TV, Env::new(true, 1.0));
    settle(&mut rt);
    let notes = rt
        .elements()
        .iter()
        .filter(|e| e.text.as_deref() == Some(NEXT_SESSION_NOTE))
        .count();
    assert_eq!(
        notes, 2,
        "controller and mouse differ from this session; scroll does not"
    );
    let texts: Vec<_> = rt.elements().into_iter().filter_map(|e| e.text).collect();
    assert!(
        !texts
            .iter()
            .any(|t| t == DeviceSetting::Controller.description()),
        "the note takes the help line's place, so the row doesn't grow"
    );
    assert!(
        texts
            .iter()
            .any(|t| t == DeviceSetting::Scroll.description())
    );
    assert!(
        shows_text(&rt, "PlayStation"),
        "the row shows the saved value"
    );
}

#[test]
fn interface_sounds_toggle_flips_in_place() {
    let mut rt = app_runtime(TV, fixture_state);
    open_settings(&mut rt);
    focus_on(&mut rt, SOUNDS_KEY);
    assert!(rt.state.preferences.values.ui_sounds);
    let row = element(&rt, SOUNDS_KEY);
    assert_eq!(row.role, "switch");
    assert_eq!(row.label.as_deref(), Some("Turn off interface sounds"));

    press(&mut rt, Key::Enter);
    assert!(!rt.state.preferences.values.ui_sounds, "A turns it off");
    assert_eq!(focused(&rt).as_deref(), Some(SOUNDS_KEY), "focus stays");
    assert!(
        shows_text(&rt, "Off"),
        "the state is spelled out, not only coloured"
    );

    rt.click(SOUNDS_KEY);
    settle(&mut rt);
    assert!(
        rt.state.preferences.values.ui_sounds,
        "a tap turns it back on"
    );
}

#[test]
fn phone_sized_window_keeps_every_row_reachable_and_on_screen() {
    let mut rt = app_runtime((412.0, 915.0), fixture_state);
    open_settings(&mut rt);
    for _ in 0..5 {
        press(&mut rt, Key::Down);
    }
    assert_eq!(focused(&rt).as_deref(), Some(UPDATE_KEY));
    let row = element(&rt, UPDATE_KEY);
    assert!(
        row.rect[0] >= 0.0 && row.rect[0] + row.rect[2] <= 412.0,
        "{row:?}"
    );
    assert!(
        row.rect[1] + row.rect[3] <= 915.0 - 56.0,
        "the focused row scrolls above the footer: {:?}",
        row.rect
    );
}

const SECTIONS: [(Capability, &str); 4] = [
    (Capability::Device, "settings/device"),
    (Capability::Sounds, "settings/sound"),
    (Capability::Pairing, "settings/pairing"),
    (Capability::Update, "settings/updates"),
];

fn with_permissions(permissions: Permissions) -> State {
    let mut s = fixture_state();
    s.domain.permissions = permissions;
    s
}

#[test]
fn by_default_there_is_no_cog_and_no_settings_page() {
    let mut rt = app_runtime(TV, || with_permissions(Permissions::default()));
    assert!(find(&rt, "shell/settings").is_none(), "no cog");
    navigate(&mut rt, Screen::Settings);
    assert_eq!(rt.state.screen, Screen::Profiles, "and no other way in");
}

#[test]
fn each_capability_alone_shows_only_its_own_section() {
    for (capability, section) in SECTIONS {
        let mut rt = app_runtime(
            TV,
            match capability {
                Capability::Device => || with_permissions(Permissions::only(&[Capability::Device])),
                Capability::Sounds => || with_permissions(Permissions::only(&[Capability::Sounds])),
                Capability::Pairing => {
                    || with_permissions(Permissions::only(&[Capability::Pairing]))
                }
                Capability::Update => || with_permissions(Permissions::only(&[Capability::Update])),
            },
        );
        assert!(
            find(&rt, "shell/settings").is_some(),
            "{section}: one capability is enough for the cog"
        );
        open_settings(&mut rt);
        for (_, other) in SECTIONS {
            assert_eq!(
                find(&rt, other).is_some(),
                other == section,
                "with only {} granted, {other} is {}",
                capability.name(),
                if other == section { "shown" } else { "absent" }
            );
        }
        let focus = focused(&rt).unwrap_or_default();
        assert!(
            focus.starts_with(&format!("{section}/")),
            "{section}: entering focuses its first row, got {focus}"
        );
    }
}

fn pairing_runtime() -> Runtime<State> {
    let mut rt = app_runtime(TV, || {
        with_permissions(Permissions::only(&[Capability::Pairing]))
    });
    open_settings(&mut rt);
    assert_eq!(focused(&rt), Some(fixture_pair_key()));
    rt
}

/// Type 2-5-8-0 on the on-screen pad with the D-pad and A, from digit 1, then move to Pair.
fn type_pin_with_the_dpad(rt: &mut Runtime<State>) {
    let digit = |n: i64| format!("dialog-pin-{n}");
    assert_eq!(focused(rt), Some(digit(1)), "the pad opens on 1");
    pad(rt, Action::Right);
    pad(rt, Action::Confirm);
    for n in [5, 8, 0] {
        pad(rt, Action::Down);
        assert_eq!(focused(rt), Some(digit(n)));
        pad(rt, Action::Confirm);
    }
    assert_eq!(rt.state.dialogs.pin(), vec![2, 5, 8, 0]);
    pad(rt, Action::Down);
    assert_eq!(focused(rt).as_deref(), Some("dialog-pin-submit"));
}

fn open_pin_pad(rt: &mut Runtime<State>) -> crate::domain::pairing::PairRequest {
    pad(rt, Action::Confirm);
    let request = crate::dev::fixtures::pair_requests().remove(0);
    assert_eq!(
        rt.state.dialogs.open,
        Some(Dialog::pair_device(request.clone()))
    );
    request
}

#[test]
fn pairing_cancel_sends_nothing_and_returns_to_the_request() {
    let mut rt = pairing_runtime();
    open_pin_pad(&mut rt);
    pad(&mut rt, Action::Confirm);
    assert_eq!(rt.state.dialogs.pin(), vec![1]);
    pad(&mut rt, Action::Back);
    assert!(rt.state.dialogs.open.is_none(), "B closes the pad");
    assert_eq!(rt.state.screen, Screen::Settings, "and only the pad");
    assert_eq!(focused(&rt), Some(fixture_pair_key()));
    assert!(!rt.state.domain.pairing.is_submitting());
    assert!(rt.state.toasts.messages().is_empty(), "nothing to report");
}

#[test]
fn pair_waits_for_four_digits_and_ignores_a_fifth() {
    let mut rt = pairing_runtime();
    open_pin_pad(&mut rt);
    for _ in 0..3 {
        pad(&mut rt, Action::Confirm);
    }
    assert!(
        !element(&rt, "dialog-pin-submit").focusable,
        "Pair is disabled until the whole PIN is in"
    );
    pad(&mut rt, Action::Confirm);
    pad(&mut rt, Action::Confirm);
    assert_eq!(
        rt.state.dialogs.pin(),
        vec![1, 1, 1, 1],
        "Moonlight PINs are 4"
    );
    assert!(element(&rt, "dialog-pin-submit").focusable);
    assert!(
        rt.elements()
            .iter()
            .filter(|e| e.text.as_deref() == Some("1"))
            .count()
            >= 5,
        "the digits are shown, not masked (four slots plus the key)"
    );
}

#[test]
fn a_pad_waiting_for_wolf_takes_no_input() {
    let mut rt = pairing_runtime();
    let request = open_pin_pad(&mut rt);
    type_pin_with_the_dpad(&mut rt);
    // No API in this runtime, so Pair can't reach Wolf: stand in for the request it sends.
    rt.update(move |s, _| s.domain.pairing.submitting = Some(request.secret));
    settle(&mut rt);
    assert!(shows_text(&rt, "Pairing…"));
    pad(&mut rt, Action::Back);
    assert!(
        rt.state.dialogs.open.is_some(),
        "B can't drop the result while Wolf is answering"
    );
    pad(&mut rt, Action::Confirm);
    assert_eq!(rt.state.dialogs.pin(), vec![2, 5, 8, 0]);
}

#[test]
fn a_finished_pairing_closes_the_pad_and_says_how_it_went() {
    use crate::domain::pairing::PairOutcome;
    use crate::ui::toast::ToastKind;
    for (outcome, kind, title) in [
        (PairOutcome::Paired, ToastKind::Info, "Device paired"),
        (
            PairOutcome::NotConfirmed,
            ToastKind::Error,
            "Pairing didn't finish",
        ),
        (
            PairOutcome::Expired,
            ToastKind::Error,
            "That request has expired",
        ),
    ] {
        let mut rt = pairing_runtime();
        let request = open_pin_pad(&mut rt);
        rt.update(move |s, tx| {
            let outcome = crate::domain::pairing::finish(s, request, outcome);
            crate::api::commit(s, tx, crate::api::Update::Done(outcome));
        });
        settle(&mut rt);
        assert!(rt.state.dialogs.open.is_none());
        assert_eq!(focused(&rt), Some(fixture_pair_key()));
        let toast = &rt.state.toasts.messages()[0];
        assert_eq!((toast.kind, toast.title.as_str()), (kind, title));
    }
}

#[test]
fn pairing_with_wolf_unreachable_goes_through_the_real_request_and_fails_cleanly() {
    let app = crate::app(crate::spec(TV, || {
        let mut s = with_permissions(Permissions::only(&[Capability::Pairing]));
        s.screen = Screen::Settings;
        s
    }));
    let handle = app.handle();
    // A real API with no Wolf behind it.
    let mut rt = app
        .on_ready(move |_| {
            let api = crate::api::Api::start(handle.clone());
            handle.update(move |s, _| s.api = Some(api));
        })
        .headless_runtime_with_on_ready(TV, Env::new(true, 1.0));
    settle(&mut rt);
    focus_on(&mut rt, fixture_pair_key());
    open_pin_pad(&mut rt);
    type_pin_with_the_dpad(&mut rt);
    pad(&mut rt, Action::Confirm);
    assert!(
        rt.state.dialogs.open.is_some() && rt.state.domain.pairing.is_submitting()
            || !rt.state.toasts.messages().is_empty(),
        "Pair sent the PIN"
    );
    for _ in 0..600 {
        rt.frame(0.016);
        if !rt.state.domain.pairing.is_submitting() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    settle(&mut rt);
    assert!(rt.state.dialogs.open.is_none(), "the pad closes");
    let toast = &rt.state.toasts.messages()[0];
    assert_eq!(toast.title, "Couldn't reach Wolf");
    assert_eq!(
        toast.description.as_deref(),
        Some("Nothing was paired. Try again.")
    );
}
