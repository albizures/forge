//! `forge-broker daemon`: only `run` and `status`; a supervisor or forgeup manages the service.
use crate::support::World;

#[test]
fn install_and_restart_are_gone() {
    let world = World::without_daemon();
    for command in ["install", "restart"] {
        let usage = world.person().run(&["daemon", command]).failed(2);
        assert!(usage.starts_with("usage: "), "{command}: {usage}");
    }
    let help = world.person().run(&["daemon", "--help"]).ok();
    let commands: Vec<&str> = help
        .split_once("Commands:\n")
        .unwrap()
        .1
        .lines()
        .take_while(|line| !line.is_empty())
        .filter_map(|line| line.split_whitespace().next())
        .collect();
    assert_eq!(commands, ["run", "status", "help"], "{help}");
}
