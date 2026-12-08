//! Image updates settings page. OWNER: settings agent.
//!
//! Port of `crates/wolf-ui/src/views/settings/image_updates.rs` plus
//! `components/{image_pull_progress,auto_update}.rs`. It shows the Wolf UI container image the
//! Dioxus page shows (source / version / status + "Update Image" with live progress), and the
//! Docker images behind the user's apps so the same check/update actions are reachable from one
//! place. All async work goes through `crate::domain` and `s.domain.pulls`; the view never blocks
//! or polls.

use std::collections::BTreeMap;

use rune::{Cx, El, ScrollSpec, Tx, col, row, text};

use crate::domain::settings::WolfUiImageState;
use crate::domain::{Loadable, PullKind, PullOutcome};
use crate::state::{Screen, State};
use crate::theme::{palette, radius, space, type_};
use crate::ui;

const WOLF_UI_UPDATE: &str = "settings/image-updates/update";
const RETRY: &str = "settings/image-updates/retry";

/// The image updates page body. Entered through the settings index.
pub fn view(s: &State, _cx: &mut Cx<State>) -> El {
    let c = palette();

    col()
        .key("settings-image-updates")
        .w_full()
        .h_full()
        .fill(c.background)
        .padding(space::S8)
        .items_center()
        .child(
            col()
                .key("settings-image-updates/scroll")
                .w_full()
                .max_w(1400.0)
                .h_full()
                .min_h(0.0)
                .scroll(ScrollSpec::default())
                .child(content(s)),
        )
}

/// Entering the page triggers the same load the Dioxus `use_resource` does when it mounts.
///
/// The shell's `navigate` must call this after switching to [`Screen::SettingsImageUpdates`];
/// a view cannot start an `api.run`. Scenes set `s.domain.wolf_ui_image` directly instead.
pub fn on_enter(s: &mut State, _tx: &mut Tx) {
    s.settings.image_updates_entered = true;
    // Dioxus settings layout scroll padding (`scroll-py-4`).
    crate::focus::set_scroll_margin(s, "settings-image-updates/scroll", space::S4);
    // Dioxus remounts the page resource on every visit: re-read the image state, but never
    // stack a second request on one already in flight.
    if !s.domain.wolf_ui_image.is_loading() {
        crate::domain::load_wolf_ui_image(s);
    }
}

fn content(s: &State) -> El {
    match &s.domain.wolf_ui_image {
        Loadable::NotLoaded | Loadable::Loading => loading_view(),
        Loadable::Failed(message) => error_view(message),
        Loadable::Ready(image) => ready_view(s, image),
    }
}

fn loading_view() -> El {
    let c = palette();
    col()
        .key("settings/image-updates/loading")
        .w_full()
        .min_h(360.0)
        .items_center()
        .justify_center()
        .gap(space::S4)
        .child(ui::spinner(36.0, c.muted_foreground))
        .child(
            text("Loading update settings")
                .font(type_::BODY)
                .color(c.muted_foreground),
        )
}

fn error_view(message: &str) -> El {
    col()
        .key("settings/image-updates/error")
        .w_full()
        .min_h(360.0)
        .justify_center()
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

fn ready_view(s: &State, image: &WolfUiImageState) -> El {
    let mut view = col()
        .key("settings/image-updates/content")
        .w_full()
        .gap(space::S5)
        .child(wolf_ui_card(s, image));
    let images = app_images(s);
    if !images.is_empty() {
        view = view.child(app_images_section(s, images));
    }
    view
}

fn wolf_ui_card(s: &State, image: &WolfUiImageState) -> El {
    let c = palette();
    let pull = s.domain.pulls.kind(&image.source);
    let outcome = s.domain.pulls.outcome(&image.source);

    let mut body = col()
        .key("settings/image-updates/panel")
        .w_full()
        .gap(space::S6)
        .padding(space::S6)
        .child(
            text("Update")
                .key("settings/image-updates/title")
                .font(type_::DIALOG_TITLE)
                .color(c.card_foreground),
        )
        .child(
            row()
                .key("settings/image-updates/tiles")
                .w_full()
                .flex_wrap()
                .gap(space::S4)
                .child(
                    info_tile(
                        "settings/image-updates/source",
                        "Current image source",
                        image.repository.clone(),
                        false,
                    )
                    .grow(2.0)
                    .min_w(240.0),
                )
                .child(
                    info_tile(
                        "settings/image-updates/version",
                        "Current image version",
                        image.version.clone(),
                        false,
                    )
                    .grow(1.0)
                    .min_w(160.0),
                )
                .child(
                    info_tile(
                        "settings/image-updates/status",
                        "Image status",
                        image_status(image.installed, outcome).to_string(),
                        outcome == Some(PullOutcome::Failed),
                    )
                    .grow(1.0)
                    .min_w(160.0),
                ),
        );

    let mut action = col()
        .key("settings/image-updates/action")
        .w_full()
        .gap(space::S4)
        .child(
            row()
                .key("settings/image-updates/action-row")
                .w_full()
                .justify_end()
                .child(wolf_ui_update_button(pull)),
        );
    if let Some(kind) = pull {
        action = action.child(pull_progress(
            "settings/image-updates/wolf/progress",
            kind.progress_label(),
            s.domain.pulls.progress(&image.source),
        ));
    }
    body = body.child(action);

    ui::card("settings/image-updates/card", body)
}

fn wolf_ui_update_button(pull: Option<PullKind>) -> El {
    let label = crate::domain::settings::WOLF_UI_IMAGE_TITLE;
    let key = WOLF_UI_UPDATE;
    match pull {
        Some(kind) => ui::Button::new(kind.progress_label())
            .key(key)
            .action_label(label)
            .size(ui::ButtonSize::Xl)
            .disabled(true)
            .content(working_content(kind.progress_label()))
            .build(),
        None => ui::Button::new("Update Image")
            .key(key)
            .action_label("Update Wolf UI image")
            .size(ui::ButtonSize::Xl)
            .on_press_tx(|s: &mut State, tx: &mut Tx| {
                crate::domain::update_wolf_ui_image(s);
                tx.instant();
            }),
    }
}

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
                .font(type_::BUTTON_LG)
                .color(c.primary_foreground),
        )
}

/// The warning-toned pull panel from `ui::progress_panel`, stacked as a column.
///
/// `ui::progress_panel` builds its `el()` root as a row (Rune's `el()` default), so its bar lands
/// beside the label instead of under it. That primitive is owned by the theme agent; this local
/// copy keeps the page's proof honest until it is fixed there.
fn pull_progress(key: &str, label: &'static str, value: u8) -> El {
    let c = palette();
    let value = value.min(100);
    col()
        .key(key)
        .w_full()
        .radius(radius::LG)
        .border(1.0, c.warning.alpha(0.3))
        .fill(c.warning.alpha(0.1))
        .px(space::S4)
        .py(space::S3)
        .child(
            row()
                .key("heading")
                .w_full()
                .justify_between()
                .gap(space::S4)
                .child(
                    text(label)
                        .key("label")
                        .font(type_::PROGRESS)
                        .color(c.warning_text)
                        .truncate(),
                )
                .child(
                    text(format!("{value}%"))
                        .key("value")
                        .font(type_::PROGRESS)
                        .color(c.warning_text),
                ),
        )
        .child(ui::progress(value, ui::ProgressTone::Warning).mt(space::S2))
}

fn info_tile(key: &str, label: &str, value: String, failed: bool) -> El {
    let c = palette();
    col()
        .key(key)
        .padding(space::S5)
        .gap(space::S3)
        .radius(radius::LG)
        .border(1.0, c.border.alpha(0.8))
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
                .color(if failed { c.destructive } else { c.foreground })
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

// --- App images: the Docker images the user's apps run, with the same check/update actions. ---

fn app_images_section(s: &State, images: Vec<AppImage>) -> El {
    let c = palette();
    col()
        .key("settings/image-updates/app-images")
        .w_full()
        .gap(space::S3)
        .child(
            row()
                .key("settings/image-updates/app-images/header")
                .w_full()
                .items_center()
                .gap(space::S3)
                .child(
                    text("App images")
                        .key("title")
                        .font(type_::CARD_TITLE)
                        .color(c.card_foreground),
                )
                .child(ui::badge(
                    ui::BadgeVariant::Neutral,
                    format!("{}", images.len()),
                )),
        )
        .children(images.into_iter().map(|image| app_image_row(s, image)))
}

struct AppImage {
    title: String,
    image: String,
    installed: bool,
}

/// Every distinct Docker image behind a loaded profile's apps (Wolf UI's own image excluded).
fn app_images(s: &State) -> Vec<AppImage> {
    let wolf_source = s
        .domain
        .wolf_ui_image
        .ready()
        .map(|image| image.source.as_str());

    // Collect deterministically: HashMap iteration and duplicate-image app titles must not
    // reorder the rows between runs.
    let mut candidates: Vec<(String, String, bool)> = Vec::new();
    for loadable in s.domain.profile_apps.values() {
        let Some(data) = loadable.ready() else {
            continue;
        };
        for app in &data.apps {
            let Some(image) = crate::domain::apps::docker_image(app) else {
                continue;
            };
            if Some(image) == wolf_source {
                continue;
            }
            let installed = data.images.get(image).copied().unwrap_or(false)
                || s.domain
                    .pulls
                    .outcome(image)
                    .is_some_and(PullOutcome::is_success);
            candidates.push((image.to_string(), app.title.clone(), installed));
        }
    }
    candidates.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));

    let mut by_image: BTreeMap<String, (String, bool)> = BTreeMap::new();
    for (image, title, installed) in candidates {
        by_image
            .entry(image)
            .and_modify(|(_, present)| *present |= installed)
            .or_insert((title, installed));
    }

    let mut images = by_image
        .into_iter()
        .map(|(image, (title, installed))| AppImage {
            title,
            image,
            installed,
        })
        .collect::<Vec<_>>();
    images.sort_by(|a, b| a.title.cmp(&b.title).then_with(|| a.image.cmp(&b.image)));
    images
}

fn app_image_row(s: &State, entry: AppImage) -> El {
    let c = palette();
    let pull = s.domain.pulls.kind(&entry.image);
    let outcome = s.domain.pulls.outcome(&entry.image);
    let (status, variant) = app_image_status(entry.installed, outcome);
    let slug = image_key(&entry.image);

    let mut row_content = col()
        .key(format!("settings/image-updates/image/{slug}"))
        .w_full()
        .padding(space::S4)
        .gap(space::S3)
        .radius(radius::LG)
        .border(1.0, c.border.alpha(0.8))
        .fill(c.background.alpha(0.35))
        .child(
            row()
                .key(format!("settings/image-updates/image/{slug}/main"))
                .w_full()
                .items_center()
                .flex_wrap()
                .gap(space::S4)
                .child(
                    col()
                        .key(format!("settings/image-updates/image/{slug}/text"))
                        .grow(1.0)
                        .min_w(220.0)
                        .gap(space::S1)
                        .child(
                            text(entry.title.clone())
                                .key("title")
                                .font(type_::BUTTON_LG)
                                .color(c.foreground)
                                .truncate(),
                        )
                        .child(
                            text(entry.image.clone())
                                .key("image")
                                .font(type_::BODY_SM)
                                .color(c.muted_foreground)
                                .truncate(),
                        ),
                )
                .child(ui::badge(variant, status))
                .child(app_image_button(&entry, pull)),
        );

    if let Some(kind) = pull {
        row_content = row_content.child(pull_progress(
            &format!("settings/image-updates/image/{slug}/progress"),
            kind.progress_label(),
            s.domain.pulls.progress(&entry.image),
        ));
    }
    row_content
}

fn app_image_button(entry: &AppImage, pull: Option<PullKind>) -> El {
    let key = app_image_update_key(&entry.image);
    let label = if entry.installed {
        "Check for Update"
    } else {
        "Download"
    };

    match pull {
        Some(kind) => ui::Button::new(kind.progress_label())
            .key(key)
            .action_label(format!("{} {}", entry.title, kind.progress_label()))
            .size(ui::ButtonSize::Lg)
            .disabled(true)
            .content(working_content(kind.progress_label()))
            .build(),
        None => {
            let title = entry.title.clone();
            let image = entry.image.clone();
            let kind = if entry.installed {
                PullKind::Update
            } else {
                PullKind::Download
            };
            ui::Button::new(label)
                .key(key)
                .action_label(format!("{label} {}", entry.title))
                .size(ui::ButtonSize::Lg)
                .on_press_tx(move |s: &mut State, tx: &mut Tx| {
                    crate::domain::image_pulls::start_image_pull(
                        s,
                        image.clone(),
                        kind,
                        title.clone(),
                    );
                    tx.instant();
                })
        }
    }
}

fn app_image_status(
    installed: bool,
    outcome: Option<PullOutcome>,
) -> (&'static str, ui::BadgeVariant) {
    match outcome {
        Some(PullOutcome::Downloaded) => ("Downloaded", ui::BadgeVariant::Neutral),
        Some(PullOutcome::UpToDate) => ("Up to date", ui::BadgeVariant::Neutral),
        Some(PullOutcome::Failed) => ("Update failed", ui::BadgeVariant::Warning),
        None if installed => ("Installed", ui::BadgeVariant::Neutral),
        None => ("Missing", ui::BadgeVariant::Warning),
    }
}

fn app_image_update_key(image: &str) -> String {
    format!("settings/image-updates/image/{}/update", image_key(image))
}

/// A focus-key-safe slug for an image reference (`ghcr.io/x/y:main` -> `ghcr-io-x-y-main`).
fn image_key(image: &str) -> String {
    image
        .chars()
        .map(|ch| {
            if ch.is_ascii_alphanumeric() {
                ch.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect()
}

// --- Scenes and proof ---

/// `--scene settings-image-updates`: the loaded page with the Dioxus page's default state
/// (the fixture pull already reported the Wolf UI image up to date).
pub fn scene_image_updates(s: &mut State) {
    crate::fixtures::fill(s);
    clear_fixture_pulls(s);
    s.screen = Screen::SettingsImageUpdates;
    s.focus.seed(WOLF_UI_UPDATE);
    rune::scene_focus(WOLF_UI_UPDATE, true);
}

/// `--scene settings-image-updates-pulling`: a Wolf UI update 63 % done (and the fixture app
/// image download at 42 %, so both progress rows are visible).
pub fn scene_image_updates_pulling(s: &mut State) {
    crate::fixtures::fill(s);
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
    s.screen = Screen::SettingsImageUpdates;
}

/// `--scene settings-image-updates-failed`: the last Wolf UI update failed.
pub fn scene_image_updates_failed(s: &mut State) {
    crate::fixtures::fill(s);
    clear_fixture_pulls(s);
    let source = s
        .domain
        .wolf_ui_image
        .ready()
        .map(|image| image.source.clone())
        .expect("fixtures fill the Wolf UI image");
    s.domain.pulls.outcomes.insert(source, PullOutcome::Failed);
    s.screen = Screen::SettingsImageUpdates;
    s.focus.seed(WOLF_UI_UPDATE);
    rune::scene_focus(WOLF_UI_UPDATE, true);
}

fn clear_fixture_pulls(s: &mut State) {
    s.domain.pulls.active.clear();
    s.domain.pulls.progress.clear();
}

#[cfg(test)]
mod tests {
    use rune::{App, AppSpec, Env, Runtime};

    use super::*;
    use crate::focus::NavDirection;

    fn fixture_state() -> State {
        let mut s = State::default();
        crate::fixtures::fill(&mut s);
        // No pull in flight: every row's action must be focusable so the Down walk is the thing
        // under test (scenes keep the fixture pull to prove per-image progress).
        clear_fixture_pulls(&mut s);
        s.screen = Screen::SettingsImageUpdates;
        s
    }

    fn settle(rt: &mut Runtime<State>) {
        for _ in 0..12 {
            rt.frame(0.016);
        }
    }

    /// The app boots with the fixture page state and a real (idle) API, exactly like production.
    fn api_state() -> State {
        fixture_state()
    }

    fn runtime_with_api() -> Runtime<State> {
        let spec = AppSpec::new("settings-test", (1280.0, 720.0), api_state, view);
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

        rt.click(WOLF_UI_UPDATE);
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
    fn down_arrow_walks_the_update_list() {
        let mut rt = Runtime::new(fixture_state(), view, (1280.0, 720.0), Env::new(true, 1.0));
        rt.frame(0.0);

        let images = app_images(&rt.state);
        assert!(
            images.len() >= 2,
            "the fixture profiles carry several Docker app images"
        );

        rt.update(|s, tx| crate::focus::focus_key(s, tx, WOLF_UI_UPDATE));
        settle(&mut rt);
        assert_eq!(rt.state.focus.current(), Some(WOLF_UI_UPDATE));

        let first = app_image_update_key(&images[0].image);
        rt.update(|s, tx| {
            assert!(crate::focus::move_focus(s, tx, NavDirection::Down));
        });
        settle(&mut rt);
        assert_eq!(
            rt.state.focus.current(),
            Some(first.as_str()),
            "Down from the Wolf UI button lands on the first app image"
        );

        let second = app_image_update_key(&images[1].image);
        rt.update(|s, tx| {
            assert!(crate::focus::move_focus(s, tx, NavDirection::Down));
        });
        settle(&mut rt);
        assert_eq!(
            rt.state.focus.current(),
            Some(second.as_str()),
            "Down again walks to the next image"
        );
    }

    #[test]
    fn on_enter_loads_once_and_records_entry() {
        let mut rt = Runtime::new(fixture_state(), view, (800.0, 600.0), Env::new(true, 1.0));
        rt.frame(0.0);
        rt.update(|s, tx| on_enter(s, tx));
        assert!(rt.state.settings.image_updates_entered);
        assert!(
            rt.state.domain.wolf_ui_image.is_ready(),
            "fixture data is not clobbered"
        );
    }
}
