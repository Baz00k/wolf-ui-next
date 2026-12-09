use super::*;
use wolf_api::profiles::AppListResponse;
use wolf_api::types::{AppCmd, AppCmdType, AppDockerType};

#[test]
fn unsuccessful_apps_response_is_an_error_not_an_empty_library() {
    let response = AppListResponse {
        apps: Vec::new(),
        success: false,
    };
    assert_eq!(
        checked_apps(response).expect_err("success false is a failure"),
        APPS_UNSUCCESSFUL
    );

    // A successful but empty response really is the empty library.
    let empty = checked_apps(AppListResponse {
        apps: Vec::new(),
        success: true,
    })
    .expect("success true is ready");
    assert!(empty.is_empty());

    // A partial list (some apps, some images unresolved) is ready as-is.
    let partial = checked_apps(AppListResponse {
        apps: vec![
            docker_app("steam", "Steam", "steam", "ghcr.io/wolf/steam"),
            cmd_app("retroarch", "RetroArch", "retroarch"),
        ],
        success: true,
    })
    .expect("success true is ready");
    assert_eq!(partial.len(), 2);
}

#[test]
fn an_unchanged_refresh_neither_swaps_state_nor_bumps_the_revision() {
    let mut s = State::default();
    crate::dev::fixtures::fill(&mut s);
    let profile_id = crate::dev::fixtures::STRESS_PROFILE_ID;
    let ready = s
        .domain
        .apps_ready(profile_id)
        .expect("fixture apps are ready")
        .clone();
    let revision = s.domain.apps_revision;

    assert!(
        !store_apps_result(&mut s, profile_id, Ok(ready.clone())),
        "the same response is dropped"
    );
    assert_eq!(s.domain.apps_revision, revision, "no redraw is requested");
    assert_eq!(s.domain.apps_ready(profile_id), Some(&ready));

    let mut changed = ready;
    changed.apps.pop();
    assert!(
        store_apps_result(&mut s, profile_id, Ok(changed.clone())),
        "a real change lands"
    );
    assert_eq!(s.domain.apps_revision, revision.wrapping_add(1));
    assert_eq!(s.domain.apps_ready(profile_id), Some(&changed));
}

#[test]
fn a_failed_refresh_shows_the_error_state_once() {
    let mut s = State::default();
    crate::dev::fixtures::fill(&mut s);
    let profile_id = crate::dev::fixtures::STRESS_PROFILE_ID;
    let revision = s.domain.apps_revision;

    assert!(store_apps_result(
        &mut s,
        profile_id,
        Err(APPS_LOAD_ERROR.to_string())
    ));
    assert_eq!(
        s.domain.apps(profile_id).and_then(Loadable::error),
        Some(APPS_LOAD_ERROR)
    );
    assert_eq!(s.domain.apps_revision, revision.wrapping_add(1));

    // The next identical failure is not another redraw.
    assert!(!store_apps_result(
        &mut s,
        profile_id,
        Err(APPS_LOAD_ERROR.to_string())
    ));
    assert_eq!(s.domain.apps_revision, revision.wrapping_add(1));
}

#[test]
fn a_reannounced_lobby_is_not_a_change_but_a_new_one_is() {
    let mut lobbies = vec![lobby(
        "lobby-1",
        "profile-1",
        "Steam",
        docker_lobby_runner("steam"),
        false,
    )];

    let same = lobbies[0].clone();
    assert!(!apply_profile_lobby_event(
        "profile-1",
        &mut lobbies,
        &WolfEvent::LobbyCreated(Box::new(same)),
    ));
    assert_eq!(lobbies.len(), 1);

    let mut renamed = lobbies[0].clone();
    renamed.name = "Steam (new)".to_string();
    assert!(apply_profile_lobby_event(
        "profile-1",
        &mut lobbies,
        &WolfEvent::LobbyCreated(Box::new(renamed.clone())),
    ));
    assert_eq!(lobbies.len(), 1);
    assert_eq!(lobbies[0].name, renamed.name);
}

#[test]
fn sorted_apps_marks_running_and_missing_image_states() {
    let apps = vec![
        docker_app("steam", "Steam", "steam", "ghcr.io/wolf/steam"),
        cmd_app("retroarch", "RetroArch", "retroarch"),
    ];
    let lobbies = vec![lobby(
        "lobby-1",
        "profile-1",
        "Steam",
        docker_lobby_runner("steam"),
        false,
    )];
    let images = HashMap::from([("ghcr.io/wolf/steam".to_string(), false)]);
    let apps = sorted_apps(
        "profile-1",
        apps,
        &lobbies,
        &images,
        &HashMap::new(),
        AppFilter::Available,
    );

    assert!(matches!(apps[0].status.kind, AppStatusKind::Playing));
    assert!(matches!(apps[1].status.kind, AppStatusKind::Ready));
}

#[test]
fn unavailable_apps_only_offer_download_action() {
    let apps = vec![docker_app("steam", "Steam", "steam", "ghcr.io/wolf/steam")];
    let images = HashMap::from([("ghcr.io/wolf/steam".to_string(), false)]);
    let app = sorted_apps(
        "profile-1",
        apps,
        &[],
        &images,
        &HashMap::new(),
        AppFilter::Available,
    )
    .into_iter()
    .next()
    .expect("app is present");

    assert!(matches!(app.status.kind, AppStatusKind::MissingImage));
    assert_eq!(app_actions(&app), vec![AppAction::Download]);
}

#[test]
fn only_docker_apps_offer_update_action() {
    let apps = vec![
        docker_app("steam", "Steam", "steam", "ghcr.io/wolf/steam"),
        cmd_app("retroarch", "RetroArch", "retroarch"),
    ];
    let apps = sorted_apps(
        "profile-1",
        apps,
        &[],
        &HashMap::new(),
        &HashMap::new(),
        AppFilter::Alphabetical,
    );

    assert_eq!(
        app_actions(&apps[0]),
        vec![AppAction::Start, AppAction::StartCoop]
    );
    assert_eq!(
        app_actions(&apps[1]),
        vec![
            AppAction::Start,
            AppAction::StartCoop,
            AppAction::CheckUpdate
        ]
    );
}

#[test]
fn lobbies_match_by_profile_mode_and_runner_identity() {
    let app = docker_app("steam", "Steam Big Picture", "steam", "ghcr.io/wolf/steam");
    let lobby = lobby(
        "lobby-1",
        "profile-1",
        "Different title",
        docker_lobby_runner("steam"),
        false,
    );

    assert!(is_app_lobby("profile-1", &app, &lobby, false));
    assert!(!is_app_lobby("other-profile", &app, &lobby, false));
    assert!(!is_app_lobby("profile-1", &app, &lobby, true));
}

#[test]
fn process_lobby_only_marks_the_named_app_as_playing() {
    let run_cmd = "sh -c \"while :; do sleep 10; done\"";
    let apps = vec![
        cmd_app("process-1", "Process One", run_cmd),
        cmd_app("process-2", "Process Two", run_cmd),
    ];
    let lobbies = vec![lobby(
        "lobby-1",
        "profile-1",
        "Process One",
        Runner::Cmd(AppCmd {
            run_cmd: run_cmd.to_string(),
            type_: AppCmdType::Process,
        }),
        false,
    )];

    let apps = sorted_apps(
        "profile-1",
        apps,
        &lobbies,
        &HashMap::new(),
        &HashMap::new(),
        AppFilter::Alphabetical,
    );

    assert!(matches!(apps[0].status.kind, AppStatusKind::Playing));
    assert!(matches!(apps[1].status.kind, AppStatusKind::Ready));
}

#[test]
fn alphabetical_sort_folds_case_while_available_keeps_api_order() {
    let apps = vec![
        cmd_app("banana", "banana", "banana"),
        cmd_app("apple", "Apple", "apple"),
        cmd_app("cherry", "cherry", "cherry"),
    ];
    let ids = |filter| {
        sorted_apps(
            "profile-1",
            apps.clone(),
            &[],
            &HashMap::new(),
            &HashMap::new(),
            filter,
        )
        .into_iter()
        .map(|card| card.id)
        .collect::<Vec<_>>()
    };

    assert_eq!(
        ids(AppFilter::Alphabetical),
        vec!["apple", "banana", "cherry"],
        "A-Z compares lowercased titles"
    );
    assert_eq!(
        ids(AppFilter::Available),
        vec!["banana", "apple", "cherry"],
        "Available only moves non-ready apps down; ready ones keep Wolf's order"
    );
}

#[test]
fn available_filter_sorts_ready_apps_first() {
    let apps = vec![
        docker_app("missing", "Alpha", "alpha", "img/missing"),
        cmd_app("ready", "Zulu", "zulu"),
    ];
    let images = HashMap::from([("img/missing".to_string(), false)]);

    let apps = sorted_apps(
        "profile-1",
        apps,
        &[],
        &images,
        &HashMap::new(),
        AppFilter::Available,
    );

    assert_eq!(apps[0].id, "ready");
    assert_eq!(apps[1].id, "missing");
    assert_eq!(AppFilter::Available.next(), AppFilter::Alphabetical);
    assert_eq!(AppFilter::Alphabetical.next(), AppFilter::Available);
    assert_eq!(AppFilter::Available.label(), "Available");
    assert_eq!(AppFilter::Alphabetical.label(), "A-Z");
}

#[test]
fn profile_lobby_events_only_touch_listed_lobbies() {
    let mut lobbies = vec![lobby(
        "lobby-1",
        "profile-1",
        "Steam",
        docker_lobby_runner("steam"),
        false,
    )];

    assert!(!apply_profile_lobby_event(
        "profile-1",
        &mut lobbies,
        &WolfEvent::LobbyStopped("lobby-2".to_string()),
    ));
    assert!(apply_profile_lobby_event(
        "profile-1",
        &mut lobbies,
        &WolfEvent::LobbyStopped("lobby-1".to_string()),
    ));
    assert!(lobbies.is_empty());

    assert!(!apply_profile_lobby_event(
        "profile-1",
        &mut lobbies,
        &WolfEvent::LobbyJoined(wolf_api::types::JoinLobbyEvent {
            lobby_id: "lobby-1".to_string(),
            moonlight_session_id: "session".to_string(),
            pin: None,
        }),
    ));
}

fn docker_app(id: &str, title: &str, name: &str, image: &str) -> App {
    App {
        av1_gst_pipeline: String::new(),
        h264_gst_pipeline: String::new(),
        hevc_gst_pipeline: String::new(),
        icon_png_path: None,
        id: id.to_string(),
        opus_gst_pipeline: String::new(),
        render_node: String::new(),
        runner: Runner::Docker(AppDocker {
            base_create_json: None,
            devices: Vec::new(),
            env: Vec::new(),
            image: image.to_string(),
            mounts: Vec::new(),
            name: name.to_string(),
            ports: Vec::new(),
            type_: AppDockerType::Docker,
        }),
        start_audio_server: false,
        start_virtual_compositor: false,
        support_hdr: false,
        title: title.to_string(),
    }
}

fn cmd_app(id: &str, title: &str, run_cmd: &str) -> App {
    App {
        av1_gst_pipeline: String::new(),
        h264_gst_pipeline: String::new(),
        hevc_gst_pipeline: String::new(),
        icon_png_path: None,
        id: id.to_string(),
        opus_gst_pipeline: String::new(),
        render_node: String::new(),
        runner: Runner::Cmd(AppCmd {
            run_cmd: run_cmd.to_string(),
            type_: AppCmdType::Process,
        }),
        start_audio_server: false,
        start_virtual_compositor: false,
        support_hdr: false,
        title: title.to_string(),
    }
}

fn lobby(id: &str, profile_id: &str, name: &str, runner: Runner, multi_user: bool) -> Lobby {
    Lobby {
        connected_sessions: Vec::new(),
        icon_png_path: None,
        id: id.to_string(),
        multi_user,
        name: name.to_string(),
        pin_required: false,
        runner,
        started_by_profile_id: profile_id.to_string(),
        stop_when_everyone_leaves: false,
    }
}

fn docker_lobby_runner(name: &str) -> Runner {
    Runner::Docker(AppDocker {
        base_create_json: None,
        devices: Vec::new(),
        env: Vec::new(),
        image: String::new(),
        mounts: Vec::new(),
        name: name.to_string(),
        ports: Vec::new(),
        type_: AppDockerType::Docker,
    })
}
