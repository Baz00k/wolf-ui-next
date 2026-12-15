//! Live tests against a running dev Wolf:
//!
//! ```sh
//! WOLF_SOCKET_PATH=/tmp/sockets/wolf.sock cargo test -- --ignored
//! ```
//!
//! It calls the same `fetch_profiles` / `fetch_apps` the loaders run off the UI thread, where the
//! HTTP, JSON parsing and image inspection live.

#[test]
#[ignore = "needs the dev Wolf API; run with WOLF_SOCKET_PATH=/tmp/sockets/wolf.sock cargo test -- --ignored"]
fn loads_profiles_and_apps_from_live_wolf() {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("tokio runtime");
    let api = wolf_api::client().expect("build Wolf client from WOLF_SOCKET_PATH");

    runtime.block_on(async move {
        let (profiles, lobbies) = crate::domain::profiles::fetch_profiles(&api)
            .await
            .expect("live Wolf returns profiles and lobbies");
        assert!(!profiles.profiles.is_empty(), "dev Wolf has profiles");
        assert!(
            lobbies.iter().all(|lobby| lobby.multi_user),
            "the profiles loader keeps only multi-user lobbies"
        );
        println!(
            "live profiles: {} ({:?})",
            profiles.profiles.len(),
            profiles
                .profiles
                .iter()
                .map(|profile| profile.id.as_str())
                .collect::<Vec<_>>()
        );

        let target = profiles
            .profiles
            .iter()
            .find(|profile| !profile.apps.is_empty())
            .expect("dev Wolf has at least one profile with apps");
        let data = crate::domain::apps::fetch_apps(&api, &target.id)
            .await
            .expect("live Wolf returns apps for the profile");
        assert_eq!(
            data.apps.len(),
            target.apps.len(),
            "fetch_apps returns the profile's apps"
        );
        assert!(
            data.images.len() <= data.apps.len(),
            "image availability is deduplicated per image"
        );
        println!(
            "live profile {:?}: {} apps, {} docker images checked",
            target.id,
            data.apps.len(),
            data.images.len()
        );
    });
}
