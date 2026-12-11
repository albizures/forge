//! The Restricted Socket: turned on in `config.toml`, owner-only, and only for token holders.
use crate::support::{TestIssuer, World, principal};
use forge_broker::{Build, Limits, Word};
use forge_tool_contract::client;
use std::{
    fs,
    os::unix::{fs::PermissionsExt, net::UnixListener},
    time::Duration,
};

/// Why the daemon would not start.
#[track_caller]
fn refused_start(world: &mut World) -> String {
    let failure = world
        .try_start(Limits::default(), Build::current())
        .unwrap_err();
    assert!(!world.socket().exists(), "{failure}");
    assert!(!world.restricted_socket().exists(), "{failure}");
    failure.to_string()
}

#[test]
fn without_a_config_there_is_no_restricted_socket_and_a_stale_one_is_removed() {
    let mut world = World::new();
    assert!(world.socket().exists());
    assert!(!world.restricted_socket().exists());
    world.stop();

    // As an earlier run with the socket on would have left it, had it crashed.
    drop(UnixListener::bind(world.restricted_socket()).unwrap());
    world.write_config("[restricted]\nenabled = false\n");
    world.start(Limits::default());
    assert!(!world.restricted_socket().exists());
}

#[test]
fn a_config_that_cannot_be_used_stops_the_start_and_says_why() {
    let mut world = World::without_daemon();
    world.write_config("[restricted]\nenabled = true\nopen = 1\n");
    let refused = refused_start(&mut world);
    assert!(
        refused.contains("config.toml") && refused.contains("restricted.open"),
        "{refused}"
    );

    world.write_config("[sockets]\n");
    let refused = refused_start(&mut world);
    assert!(refused.contains("unknown key sockets"), "{refused}");

    world.write_config("[restricted]\nenabled = \"yes\"\n");
    let refused = refused_start(&mut world);
    assert!(
        refused.contains("restricted.enabled is true or false"),
        "{refused}"
    );

    world.write_config("[restricted\n");
    let refused = refused_start(&mut world);
    assert!(refused.contains("config.toml is not TOML"), "{refused}");

    let config = world.daemon_directory().join("config.toml");
    fs::remove_file(&config).unwrap();
    fs::create_dir(&config).unwrap();
    let refused = refused_start(&mut world);
    assert!(refused.contains("could not read config.toml"), "{refused}");
}

#[test]
fn the_socket_on_with_no_issuer_stops_the_start_before_anything_is_bound() {
    let mut world = World::without_daemon();
    world.write_config("[restricted]\nenabled = true\n");
    let refused = refused_start(&mut world);
    assert!(refused.starts_with("refused: "), "{refused}");
    assert!(refused.contains("no Issuer is trusted"), "{refused}");
    assert!(refused.contains("forge-broker trust add"), "{refused}");
}

#[test]
fn the_restricted_socket_is_owner_only_and_answers_the_status_query_without_a_token() {
    let issuer = TestIssuer::new();
    let mut world = World::restricted(&issuer);
    let mode = fs::metadata(world.restricted_socket())
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o777, 0o600);
    let status = client::status(&world.restricted_socket(), Duration::from_secs(10)).unwrap();
    assert_eq!(status.identity.name, "broker");

    // Both sockets go when the daemon stops.
    world.stop();
    assert!(!world.socket().exists());
    assert!(!world.restricted_socket().exists());
}

#[test]
fn a_request_without_a_token_is_refused_on_the_restricted_socket() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    // A host Session that reached the Restricted Socket, with no FORGE_IDENTITY.
    let caller = world
        .token_holder(&issuer.token(&principal()))
        .without_env("FORGE_IDENTITY")
        .env("AI_AGENT", "claude-code_2-1-333_agent")
        .env("CLAUDE_CODE_SESSION_ID", "s1");
    let refused = caller.run(&["register", "--name", "host"]).failed(5);
    assert_eq!(
        refused,
        "no identity: no Identity Token was sent, and the Restricted Socket serves only requests that carry one.\n\
         next: tell your user. Agents on the Restricted Socket need FORGE_IDENTITY set.\n"
    );
    // Nothing was registered.
    assert!(!world.person().run(&["agents"]).ok().contains("host"));
}

#[test]
fn each_refused_token_names_the_check_that_failed() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let someone = principal();
    let stranger = TestIssuer::new();
    let mut tampered = issuer.token(&someone);
    // A different signature.
    let at = tampered.rfind('.').unwrap() - 3;
    let changed = if &tampered[at..=at] == "A" { "B" } else { "A" };
    tampered.replace_range(at..=at, changed);
    for (token, because) in [
        ("not-a-token".to_owned(), "not a PASETO v4.public token"),
        (
            stranger.token(&someone),
            "it was signed by a key that is not trusted",
        ),
        (issuer.expired(&someone), "it has expired"),
        (tampered, "its signature fails"),
    ] {
        let refused = world.token_holder(&token).run(&["register"]).failed(5);
        assert_eq!(
            refused,
            format!(
                "token refused: the Identity Token was refused: {because}.\n\
                 next: tell your user. Do not register again.\n"
            )
        );
    }
    assert_eq!(Word::TokenRefused.exit_code(), 5);
}

#[test]
fn the_daemon_logs_why_a_token_was_refused_and_its_key_id_but_never_the_token() {
    let issuer = TestIssuer::new();
    let mut world = World::restricted(&issuer);
    world.stop();
    let daemon = world.daemon_process();
    let stranger = TestIssuer::new();
    let token = stranger.token(&principal());
    world.token_holder(&token).run(&["register"]).failed(5);
    let log = daemon.terminate().stderr;
    let line = log
        .lines()
        .find(|line| line.contains("refused an Identity Token"))
        .unwrap_or_else(|| panic!("{log}"));
    assert!(line.contains("key that is not trusted"), "{line}");
    assert!(line.contains(&stranger.key_id()), "{line}");
    let signed = token.rsplit_once('.').unwrap().0;
    assert!(!log.contains(signed), "{log}");
}

#[test]
fn the_last_issuer_cannot_be_removed_while_the_restricted_socket_is_on() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let operator = world.person();
    let refused = operator
        .run(&["trust", "remove", &issuer.public(), "--operator"])
        .failed(1);
    assert!(refused.starts_with("refused: "), "{refused}");
    assert!(refused.contains("the Restricted Socket is on"), "{refused}");

    // With another trusted, the first can go.
    let other = TestIssuer::new();
    world.trust(&other);
    operator
        .run(&["trust", "remove", &issuer.public(), "--operator"])
        .ok();
}

#[test]
fn the_operators_commands_are_refused_on_the_restricted_socket() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let holder = world.token_holder(&issuer.token(&principal()));
    let refused = holder.run(&["trust", "list", "--operator"]).failed(1);
    assert!(refused.contains("not for a token holder"), "{refused}");
}

#[test]
fn a_token_holder_cannot_spawn_on_either_socket() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let token = issuer.token(&principal());
    let parent = world.parent("planner");
    for holder in [
        world
            .token_holder(&token)
            .in_herdr(&world.herdr_socket())
            .env("HERDR_WORKSPACE_ID", "w1")
            .env("AI_AGENT", "claude-code_2-1-333_agent")
            .env("CLAUDE_CODE_SESSION_ID", "s-holder"),
        parent.env("FORGE_IDENTITY", token.as_str()),
    ] {
        let refused = holder.run_input(&["spawn", "claude"], "Look.").failed(1);
        assert!(refused.contains("not for a token holder"), "{refused}");
    }
}
