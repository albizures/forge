//! What release 2 took away or renamed: Spawn's commands and routes are gone, and `agents` is
//! `participants` now, with no stub, alias or warning.
use crate::support::{World, post};
use forge_broker::Build;

#[test]
fn spawn_instructions_and_their_guide_are_unknown_commands() {
    let world = World::new();
    let planner = world.participant("planner");
    for (args, unknown) in [
        (&["spawn", "claude"][..], "unrecognized subcommand 'spawn'"),
        (&["instructions"], "unrecognized subcommand 'instructions'"),
        (&["guide", "spawn"], "unexpected argument 'spawn'"),
    ] {
        let refused = planner.run_input(args, "Look.").failed(2);
        assert!(
            refused.starts_with("usage: ") && refused.contains(unknown),
            "{args:?}: {refused}"
        );
    }
    let help = world.person().run(&["--help"]).ok();
    for gone in ["spawn", "instructions", "Instructions"] {
        assert!(!help.contains(gone), "{gone} in {help}");
    }
}

#[test]
fn the_daemon_knows_no_spawn_routes() {
    let world = World::new();
    for path in ["/spawn", "/instructions"] {
        let answer = post(
            &world.socket(),
            &format!(
                "POST {path} HTTP/1.1\r\nhost: broker\r\ncontent-type: application/json\r\n\
                 x-broker-protocol: {}\r\nconnection: close\r\ncontent-length: 2\r\n\r\n{{}}",
                Build::current().protocol,
            ),
        );
        assert!(answer.starts_with("HTTP/1.1 404 "), "{path}: {answer}");
    }
}

#[test]
fn agents_is_an_unknown_command_and_route_now_that_it_is_participants() {
    let world = World::new();
    world.participant("planner");
    let refused = world.person().run(&["agents"]).failed(2);
    assert!(
        refused.starts_with("usage: ") && refused.contains("unrecognized subcommand 'agents'"),
        "{refused}"
    );
    let help = world.person().run(&["--help"]).ok();
    assert!(help.contains("participants"), "{help}");
    // Only the lines that send coding agents to the guide speak of agents.
    for line in help.lines().filter(|line| !line.contains("guide")) {
        assert!(
            !line.contains("Agent") && !line.contains("agents"),
            "{line}"
        );
    }
    let answer = post(
        &world.socket(),
        &format!(
            "POST /agents HTTP/1.1\r\nhost: broker\r\ncontent-type: application/json\r\n\
             x-broker-protocol: {}\r\nconnection: close\r\ncontent-length: 2\r\n\r\n{{}}",
            Build::current().protocol,
        ),
    );
    assert!(answer.starts_with("HTTP/1.1 404 "), "{answer}");
}
