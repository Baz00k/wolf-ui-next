//! The `fixtures-dump` scene: a full-screen text dump of the fixture domain data. The snapshot
//! proves the fixtures (and so the domain models) parse; it doubles as a quick state inspector.

use std::collections::HashMap;

use wolf_api::types::Runner;

use crate::domain::apps::{AppFilter, AppsData};
use crate::domain::{Loadable, Remote};
use crate::state::State;

use super::fixtures::{app_cards, fill};
use super::{DevScreen, show};

/// `--scene fixtures-dump`: fill everything and show the dump.
pub fn scene(s: &mut State) {
    fill(s);
    show(s, DevScreen::FixturesDump);
}

/// A full-screen text dump of the domain data.
pub fn view(s: &State, cx: &mut rune::Cx<State>) -> rune::El {
    use rune::tok::{self, type_};
    use rune::{col, text};

    let theme = tok::theme(cx.system_dark());
    col()
        .w_full()
        .h_full()
        .px(20.0)
        .py(14.0)
        .gap(1.0)
        .fill(theme.bg)
        .children(dump_lines(s).into_iter().map(|line| {
            let secondary = line.starts_with("  ");
            text(line).font(type_::BODY.mono()).color(if secondary {
                theme.text_secondary
            } else {
                theme.text
            })
        }))
}

/// Plain-text lines proving what the fixtures loaded.
fn dump_lines(s: &State) -> Vec<String> {
    let mut lines = Vec::new();
    lines.push(format!(
        "wolf-ui-rune fixtures  profiles={}  settings={}  autoupdate={}",
        loadable_state(&s.domain.profiles.data),
        s.domain.permissions.names(),
        if s.domain.auto_update_enabled {
            "on"
        } else {
            "off"
        },
    ));

    match s.domain.profiles.data.ready() {
        Some(data) => {
            lines.push(format!(
                "profiles ready: {} profiles",
                data.profiles().len()
            ));
            for profile in data.profiles() {
                let pin = profile
                    .pin
                    .as_ref()
                    .map(|pin| format!(" pin={pin:?}"))
                    .unwrap_or_default();
                lines.push(format!(
                    "  {} ({}) apps={} icon={}{}",
                    profile.name,
                    profile.id,
                    profile.apps.len(),
                    profile.icon_png_path,
                    pin
                ));
            }
        }
        None => lines.push(format!(
            "profiles: {}",
            loadable_state(&s.domain.profiles.data)
        )),
    }

    let multi_user = s
        .domain
        .lobbies
        .iter()
        .filter(|lobby| lobby.multi_user)
        .count();
    lines.push(format!(
        "lobbies: {} listed, {} multi-user",
        s.domain.lobbies.len(),
        multi_user
    ));
    for lobby in &s.domain.lobbies {
        lines.push(format!(
            "  {} [{}] owner={} sessions={} pin={} runner={}",
            lobby.name,
            if lobby.multi_user { "multi" } else { "solo" },
            lobby.started_by_profile_id,
            lobby.connected_sessions.len(),
            lobby.pin_required,
            runner_label(&lobby.runner),
        ));
    }

    for (profile_id, remote) in sorted_app_profiles(&s.domain.profile_apps) {
        let loadable = &remote.data;
        let Some(data) = loadable.ready() else {
            lines.push(format!("apps {profile_id}: {}", loadable_state(loadable)));
            continue;
        };
        let cards = app_cards(data, profile_id, AppFilter::Alphabetical);
        let docker = cards.iter().filter(|card| card.runner == "Docker").count();
        let playing = cards
            .iter()
            .filter(|card| card.status.kind == crate::domain::apps::AppStatusKind::Playing)
            .count();
        let missing = cards
            .iter()
            .filter(|card| card.status.kind == crate::domain::apps::AppStatusKind::MissingImage)
            .count();
        lines.push(format!(
            "apps {profile_id}: ready {} apps (docker {}, process {}, playing {}, missing image {})",
            cards.len(),
            docker,
            cards.len() - docker,
            playing,
            missing
        ));
        for card in &cards {
            let actions = crate::domain::apps::app_actions(card)
                .into_iter()
                .map(|action| action.label())
                .collect::<Vec<_>>()
                .join(", ");
            lines.push(format!(
                "  {} [{}] {} / {}",
                card.title, card.runner, card.status.label, actions
            ));
        }
    }

    let mut active = s.domain.pulls.active().collect::<Vec<_>>();
    let mut outcomes = s.domain.pulls.outcomes().collect::<Vec<_>>();
    lines.push(format!(
        "image pulls: {} active, {} outcomes",
        active.len(),
        outcomes.len()
    ));
    active.sort_by_key(|(image, _, _)| *image);
    for (image, kind, progress) in active {
        lines.push(format!(
            "  {} {} {}%",
            image,
            kind.progress_label(),
            progress
        ));
    }
    outcomes.sort_by_key(|(image, _)| *image);
    for (image, outcome) in outcomes {
        lines.push(format!("  {} outcome={outcome:?}", image));
    }

    lines.push(format!(
        "session: {}",
        match &s.domain.session_id {
            Ok(session_id) => session_id.clone(),
            Err(error) => error.clone(),
        }
    ));
    if let Some(image) = s.domain.wolf_ui_image.data.ready() {
        lines.push(format!(
            "wolf ui image: {} (version {}) installed={}",
            image.source, image.version, image.installed
        ));
    }

    lines
}

fn loadable_state<T>(loadable: &Loadable<T>) -> &'static str {
    match loadable {
        Loadable::NotLoaded => "not loaded",
        Loadable::Loading => "loading",
        Loadable::Ready(_) => "ready",
        Loadable::Failed(_) => "failed",
    }
}

fn sorted_app_profiles(
    apps: &HashMap<String, Remote<AppsData>>,
) -> Vec<(&String, &Remote<AppsData>)> {
    let mut entries = apps.iter().collect::<Vec<_>>();
    entries.sort_by_key(|(profile_id, _)| profile_id.as_str());
    entries
}

fn runner_label(runner: &Runner) -> &'static str {
    match runner {
        Runner::Docker(_) => "docker",
        Runner::Cmd(_) => "process",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dump_lines_prove_the_fixtures_loaded() {
        let mut s = State::default();
        fill(&mut s);
        let dump = dump_lines(&s).join("\n");

        assert!(dump.contains("profiles ready: 4 profiles"), "{dump}");
        assert!(dump.contains("Bob (bob) apps=2"), "{dump}");
        assert!(dump.contains("pin=[1, 2, 3, 4]"), "{dump}");
        assert!(dump.contains("apps stress: ready 12 apps"), "{dump}");
        assert!(dump.contains("docker 3, process 9"), "{dump}");
        assert!(dump.contains("playing 1, missing image 1"), "{dump}");
        assert!(dump.contains("Alice's lobby"), "{dump}");
        assert!(dump.contains("image pulls: 1 active"), "{dump}");
        assert!(dump.contains("42%"), "{dump}");
        assert!(dump.contains("session: fixture-session-1"), "{dump}");
    }

    #[test]
    fn dump_lines_render_loading_and_failed_states() {
        let mut s = State::default();
        s.domain.profiles.data = Loadable::Loading;
        let dump = dump_lines(&s).join("\n");
        assert!(dump.contains("profiles=loading"), "{dump}");
        assert!(dump.contains("profiles: loading"), "{dump}");

        let mut s = State::default();
        s.domain.profiles.data = Loadable::Failed("Wolf is offline.".to_string());
        let dump = dump_lines(&s).join("\n");
        assert!(dump.contains("profiles=failed"), "{dump}");
    }
}
