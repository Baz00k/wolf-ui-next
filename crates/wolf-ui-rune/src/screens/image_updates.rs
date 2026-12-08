//! Image updates settings section. OWNER: settings agent.
//!
//! Port of `crates/wolf-ui/src/views/settings/image_updates.rs` plus
//! `components/{image_pull_progress,auto_update}.rs`. It is the one section the Dioxus settings
//! layout lists: the Wolf UI container image (source / version / status + "Update Image" with
//! live progress) inside the shared sidebar + content layout
//! ([`crate::screens::settings::layout`]). All async work goes through `crate::domain` and
//! `s.domain.pulls`; the view never blocks or polls.

use rune::{Cx, El, TextStyle, Tx, col, row, text};

use crate::domain::settings::WolfUiImageState;
use crate::domain::{Loadable, PullKind, PullOutcome};
use crate::state::{Screen, State};
use crate::theme::{palette, radius, space, type_};
use crate::ui;

/// Focus key of the "Update Image" action (also the screen's entry focus).
pub const UPDATE_KEY: &str = "settings/image-updates/update";
const RETRY: &str = "settings/image-updates/retry";

/// Dioxus `text-3xl sm:text-4xl font-bold tracking-tight` page heading.
const PAGE_TITLE: TextStyle = TextStyle::new(36.0, 700.0).lh(40.0).tracking(-0.9);

/// The image updates page inside the settings layout.
pub fn view(s: &State, cx: &mut Cx<State>) -> El {
    let content = body(s, cx);
    crate::screens::settings::layout(s, cx, content)
}

/// Entering the page triggers the same load the Dioxus `use_resource` does on mount.
///
/// The shell's `navigate` calls this after switching to [`Screen::SettingsImageUpdates`];
/// a view cannot start an `api.run`. Scenes set `s.domain.wolf_ui_image` directly instead.
pub fn on_enter(s: &mut State, tx: &mut Tx) {
    s.settings.image_updates_entered = true;
    // Dioxus autofocuses the selected sidebar item, not the page action.
    crate::screens::settings::on_enter(s, tx);
    // Dioxus settings layout scroll padding (`scroll-py-4`).
    crate::focus::set_scroll_margin(s, "settings-image-updates/scroll", space::S4);
    // Dioxus remounts the page resource on every visit: re-read the image state, but never
    // stack a second request on one already in flight.
    if !s.domain.wolf_ui_image.is_loading() {
        crate::domain::load_wolf_ui_image(s);
    }
}

/// The section body: loading, load error, or the update panel.
pub fn body(s: &State, cx: &mut Cx<State>) -> El {
    match &s.domain.wolf_ui_image {
        Loadable::NotLoaded | Loadable::Loading => loading_view(),
        Loadable::Failed(message) => error_view(message),
        Loadable::Ready(image) => ready_view(s, cx, image),
    }
}

fn loading_view() -> El {
    let c = palette();
    // Dioxus `w-full h-full grid place-items-center` with `m-8 h-8 w-8` Spinner.
    col()
        .key("settings/image-updates/loading")
        .w_full()
        .grow(1.0)
        .min_h(320.0)
        .items_center()
        .justify_center()
        .padding(space::S8)
        // Dioxus `Spinner` paints in `currentColor`, which the page inherits as `--foreground`.
        .child(ui::spinner(32.0, c.foreground))
}

fn error_view(message: &str) -> El {
    // Dioxus renders the StatusAlert directly in the content pane: top-aligned, `mx-auto`
    // horizontally, no extra padding of its own.
    col()
        .key("settings/image-updates/error")
        .w_full()
        .child(ui::status_alert(
            Some("Update settings unavailable".to_string()),
            message.to_string(),
            ui::StatusAlertVariant::Error,
            Some(
                ui::Button::new("Retry")
                    .key(RETRY)
                    .size(ui::ButtonSize::Lg)
                    .on_press_tx(|s: &mut State, tx: &mut Tx| {
                        crate::domain::load_wolf_ui_image(s);
                        tx.instant();
                    }),
            ),
        ))
}

fn ready_view(s: &State, cx: &mut Cx<State>, image: &WolfUiImageState) -> El {
    let scale = crate::theme::scale(cx);
    let wide = cx.window_size().0 >= 1280.0;
    let c = palette();
    let pull = s.domain.pulls.kind(&image.source);
    let outcome = s.domain.pulls.outcome(&image.source);

    // CardContent `space-y-6 px-6 py-6 sm:px-10 sm:py-8`.
    let (pad_x, pad_y) = if wide {
        (space::S10, space::S8)
    } else {
        (space::S6, space::S6)
    };

    let content = col()
        .key("settings/image-updates/panel")
        .w_full()
        .gap(space::S6 * scale)
        .px(pad_x * scale)
        .py(pad_y * scale)
        .child(
            text("Update")
                .key("settings/image-updates/title")
                .font(PAGE_TITLE)
                .color(c.card_foreground),
        )
        .child(tiles(cx, image, outcome, scale, wide))
        .child(action(s, image, pull, scale, wide));

    ui::card("settings/image-updates/card", content)
}

/// `grid grid-cols-1 gap-4 sm:grid-cols-2 lg:grid-cols-4`, source `sm:col-span-2`.
fn tiles(
    cx: &mut Cx<State>,
    image: &WolfUiImageState,
    outcome: Option<PullOutcome>,
    scale: f32,
    wide: bool,
) -> El {
    let window = cx.window_size().0;
    let gap = space::S4 * scale;
    let columns = if window >= 1920.0 {
        4
    } else if wide {
        2
    } else {
        1
    };
    let px = if wide { 48.0 } else { 24.0 } * scale;
    let sidebar = if wide {
        288.0 * scale + space::S6 * scale
    } else {
        0.0
    };
    let card_pad = if wide { space::S10 } else { space::S6 } * scale;
    let content_width = (window - 2.0 * px - sidebar).max(240.0);
    let inner = (content_width - 4.0 - 2.0 * card_pad).max(160.0);
    let single = if columns == 1 {
        inner
    } else {
        ((inner - gap * (columns - 1) as f32) / columns as f32).max(120.0)
    };
    let source = if columns == 4 {
        single * 2.0 + gap
    } else {
        inner
    };

    row()
        .key("settings/image-updates/tiles")
        .w_full()
        .flex_wrap()
        .gap(gap)
        .child(
            info_tile(
                "settings/image-updates/source",
                "Current image source",
                image.repository.clone(),
                false,
            )
            .w(source),
        )
        .child(
            info_tile(
                "settings/image-updates/version",
                "Current image version",
                image.version.clone(),
                false,
            )
            .w(single),
        )
        .child(
            info_tile(
                "settings/image-updates/status",
                "Image status",
                image_status(image.installed, outcome).to_string(),
                outcome == Some(PullOutcome::Failed),
            )
            .w(single),
        )
}

/// `flex flex-col gap-4`: the right-aligned Update action, then live progress under it.
fn action(
    s: &State,
    image: &WolfUiImageState,
    pull: Option<PullKind>,
    scale: f32,
    wide: bool,
) -> El {
    let mut column = col()
        .key("settings/image-updates/action")
        .w_full()
        .gap(space::S4 * scale);

    let mut button_row = row().key("settings/image-updates/action-row").w_full();
    button_row = if wide {
        button_row.justify_end()
    } else {
        button_row.justify_center()
    };
    column = column.child(button_row.child(update_button(pull)));

    if let Some(kind) = pull {
        // Dioxus `ImagePullProgress` -> `ProgressPanel` warning tone.
        column = column.child(ui::progress_panel(
            kind.progress_label(),
            s.domain.pulls.progress(&image.source),
            ui::ProgressTone::Warning,
        ));
    }
    column
}

fn update_button(pull: Option<PullKind>) -> El {
    match pull {
        Some(kind) => ui::Button::new(kind.progress_label())
            .key(UPDATE_KEY)
            .action_label("Update image")
            .size(ui::ButtonSize::Xl)
            .disabled(true)
            .content(working_content(kind.progress_label()))
            .build(),
        None => ui::Button::new("Update Image")
            .key(UPDATE_KEY)
            .action_label("Update image")
            .size(ui::ButtonSize::Xl)
            .on_press_tx(|s: &mut State, tx: &mut Tx| {
                crate::domain::update_wolf_ui_image(s);
                tx.instant();
            }),
    }
}

/// Spinner + "Updating" inside the disabled button, like the Dioxus action.
fn working_content(label: &'static str) -> El {
    let c = palette();
    row()
        .key("working")
        .items_center()
        .gap(space::S3)
        .child(ui::spinner(20.0, c.primary_foreground))
        .child(
            text(label)
                .key("label")
                .font(type_::BUTTON_XL)
                .color(c.primary_foreground),
        )
}

/// `rounded-lg border border-border/80 bg-background/35 p-5` with a label and a value.
///
/// `border-border/80` is the 15 % white border token at 80 % → 12 % white (`border_strong`), not
/// `Color::alpha(0.8)`, which would replace the token's alpha and paint an 80 % white ring. The
/// border takes layout space, like CSS, so the label starts 1 pt inside the tile.
fn info_tile(key: &str, label: &str, value: String, failed: bool) -> El {
    let c = palette();
    col()
        .key(key)
        .padding(space::S5)
        .gap(space::S3)
        .radius(radius::LG)
        .border(1.0, c.border_strong)
        .border_layout()
        .fill(c.background.alpha(0.35))
        .child(
            text(label.to_string())
                .key("label")
                .font(type_::LABEL)
                .color(c.muted_foreground)
                .text_case(rune::TextCase::Uppercase)
                .wrap(),
        )
        .child(
            text(value)
                .key("value")
                .font(type_::CARD_TITLE)
                .color(if failed {
                    c.destructive_foreground
                } else {
                    c.foreground
                })
                .wrap(),
        )
}

/// The status text from the Dioxus page, verbatim.
fn image_status(installed: bool, outcome: Option<PullOutcome>) -> &'static str {
    match outcome {
        Some(PullOutcome::Downloaded) => "Restart to apply",
        Some(PullOutcome::UpToDate) => "Up to date",
        Some(PullOutcome::Failed) => "Update failed",
        None if installed => "Installed",
        None => "Missing",
    }
}

// --- Scenes and proof ---

fn scene_common(s: &mut State) {
    crate::fixtures::fill(s);
    s.screen = Screen::SettingsImageUpdates;
    s.settings.focus_handled();
    // Dioxus mounts the layout with the selected sidebar item autofocused, so that is the state
    // every settings scene starts in (Arrow Right then reaches the page action).
    let entry = crate::screens::settings::IMAGE_UPDATES_ENTRY;
    s.shell.focus_pending = false;
    s.focus.seed(entry);
    rune::scene_focus(entry, true);
}

fn clear_fixture_pulls(s: &mut State) {
    s.domain.pulls = crate::domain::ImagePullsState::default();
}

/// `--scene settings-image-updates`: the loaded page with nothing in flight, the state Dioxus
/// mounts (`Installed`, no pull outcome).
pub fn scene_image_updates(s: &mut State) {
    scene_common(s);
    clear_fixture_pulls(s);
}

/// `--scene settings-image-updates-missing`: the configured Wolf UI image is not present.
pub fn scene_image_updates_missing(s: &mut State) {
    scene_common(s);
    clear_fixture_pulls(s);
    if let Some(image) = s.domain.wolf_ui_image.ready_mut() {
        image.installed = false;
    }
}

/// `--scene settings-image-updates-downloaded`: a new image is on disk, restart pending.
pub fn scene_image_updates_downloaded(s: &mut State) {
    scene_common(s);
    clear_fixture_pulls(s);
    s.domain.pulls.outcomes.insert(
        crate::fixtures::WOLF_UI_IMAGE.to_string(),
        PullOutcome::Downloaded,
    );
}

/// `--scene settings-image-updates-pulling`: a Wolf UI update 63 % done.
pub fn scene_image_updates_pulling(s: &mut State) {
    scene_common(s);
    let source = s
        .domain
        .wolf_ui_image
        .ready()
        .map(|image| image.source.clone())
        .expect("fixtures fill the Wolf UI image");
    s.domain.pulls.outcomes.remove(&source);
    s.domain
        .pulls
        .active
        .insert(source.clone(), PullKind::Update);
    s.domain.pulls.progress.insert(source, 63);
}

/// `--scene settings-image-updates-failed`: the last Wolf UI update failed.
pub fn scene_image_updates_failed(s: &mut State) {
    scene_common(s);
    clear_fixture_pulls(s);
    let source = s
        .domain
        .wolf_ui_image
        .ready()
        .map(|image| image.source.clone())
        .expect("fixtures fill the Wolf UI image");
    s.domain.pulls.outcomes.insert(source, PullOutcome::Failed);
}

/// `--scene settings-image-updates-loading`: the resource is still loading.
pub fn scene_image_updates_loading(s: &mut State) {
    scene_common(s);
    s.domain.wolf_ui_image.set_loading();
}

/// `--scene settings-image-updates-unavailable`: loading the image state failed.
pub fn scene_image_updates_unavailable(s: &mut State) {
    scene_common(s);
    s.domain.wolf_ui_image.set_failed(
        "Update settings could not load Moonlight apps from Wolf. Check that Wolf is running, then try again."
            .to_string(),
    );
}

#[cfg(test)]
mod tests {
    use rune::{App, AppSpec, Env, Runtime};

    use super::*;

    fn fixture_state() -> State {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        // No pull in flight: the Update action must be focusable.
        clear_fixture_pulls(&mut s);
        s.screen = Screen::SettingsImageUpdates;
        s.settings.focus_handled();
        s
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..12 {
            rt.frame(0.016);
        }
    }

    /// The app boots with the fixture page state and a real (idle) API, exactly like production.
    fn runtime_with_api() -> Runtime<State> {
        let spec = AppSpec::new(
            "settings-test",
            (1280.0, 720.0),
            fixture_state,
            crate::screens::view,
        );
        let app = App::new(spec);
        let handle = app.handle();
        app.on_ready(move |_| {
            let api = crate::api::Api::start(handle.clone());
            handle.update(move |s, _| s.api = Some(api));
        })
        .headless_runtime_with_on_ready((1280.0, 720.0), Env::new(true, 1.0))
    }

    #[test]
    fn update_button_starts_a_wolf_ui_pull() {
        let mut rt = runtime_with_api();
        rt.frame(0.0);
        rt.frame(1.0 / 60.0);
        assert!(rt.state.api.is_some(), "on_ready installs the API");

        rt.click(UPDATE_KEY);
        assert_eq!(
            rt.state.domain.pulls.kind(crate::fixtures::WOLF_UI_IMAGE),
            Some(PullKind::Update),
            "pressing Update calls domain::update_wolf_ui_image -> start_image_pull"
        );
        assert!(
            rt.state
                .domain
                .pulls
                .is_pulling(crate::fixtures::WOLF_UI_IMAGE)
        );
    }

    #[test]
    fn entering_focuses_the_selected_sidebar_item() {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        clear_fixture_pulls(&mut s);
        let mut rt = Runtime::new(
            s,
            crate::screens::view,
            (1280.0, 720.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        settle(&mut rt);

        // The cog / sidebar path: navigate(), which runs `on_enter` exactly like the app.
        rt.update(|s, tx| {
            crate::screens::navigate(s, tx, Screen::SettingsImageUpdates);
        });
        settle(&mut rt);
        assert_eq!(
            rt.state.focus.current(),
            Some(crate::screens::settings::IMAGE_UPDATES_ENTRY),
            "Dioxus autofocuses the selected sidebar item, not the page action"
        );
    }

    #[test]
    fn on_enter_loads_once_and_records_entry() {
        let mut rt = Runtime::new(
            fixture_state(),
            crate::screens::view,
            (800.0, 600.0),
            Env::new(true, 1.0),
        );
        rt.frame(0.0);
        rt.update(|s, tx| on_enter(s, tx));
        assert!(rt.state.settings.image_updates_entered);
        assert!(
            rt.state.domain.wolf_ui_image.is_ready(),
            "fixture data is not clobbered: no API means no reload"
        );
        assert_eq!(
            rt.state.settings.entry_focus.as_deref(),
            Some(crate::screens::settings::IMAGE_UPDATES_ENTRY)
        );
    }

    #[test]
    fn info_tiles_match_the_dioxus_border_fill_and_column_widths() {
        let mut rt = Runtime::new(
            fixture_state(),
            crate::screens::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);
        let tile = |key: &str| {
            rt.elements()
                .into_iter()
                .find(|e| e.key.as_deref() == Some(key))
                .unwrap_or_else(|| panic!("{key} missing"))
        };
        let c = palette();
        let source = tile("settings/image-updates/source");
        let version = tile("settings/image-updates/version");
        let status = tile("settings/image-updates/status");

        // `border-border/80` on the card fill samples #232323 (35/255) in the Dioxus still.
        assert_eq!(
            source.border_color,
            Some(c.border_strong),
            "12 % white, not Color::alpha(0.8)"
        );
        assert_eq!(source.fill, c.background.alpha(0.35), "bg-background/35");
        // The Dioxus grid at 1920: 706 / 345 / 345 in a 4-track `gap-4` grid (source spans 2).
        assert_eq!(source.rect[2], 706.0);
        assert_eq!(version.rect[2], 345.0);
        assert_eq!(status.rect[2], 345.0);
        // Border takes layout space (Dioxus `border`), so the tile is inset inside the card.
        assert_eq!(source.rect[0], 402.0, "card border-2 + px-10");
    }

    #[test]
    fn progress_scene_shows_the_panel_and_disables_the_action() {
        let mut s = fixture_state();
        scene_image_updates_pulling(&mut s);
        assert_eq!(s.domain.pulls.progress(crate::fixtures::WOLF_UI_IMAGE), 63);

        let mut rt = Runtime::new(
            s,
            crate::screens::view,
            (1920.0, 1080.0),
            Env::new(true, 1.0),
        );
        settle(&mut rt);
        assert!(
            rt.elements()
                .iter()
                .any(|e| e.text.as_deref() == Some("63%")),
            "the warning progress panel renders the whole percent"
        );
        let action = rt
            .elements()
            .into_iter()
            .find(|e| e.key.as_deref() == Some(UPDATE_KEY))
            .expect("update action");
        assert!(!action.focusable, "a pulling action is disabled");
    }
}
