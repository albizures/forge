//! Spawn left broker in release 2: its commands and routes are gone, with no stub and no warning.
use crate::support::{World, post};
use forge_broker::Build;

#[test]
fn spawn_instructions_and_their_guide_are_unknown_commands() {
    let world = World::new();
    let planner = world.agent("planner");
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
