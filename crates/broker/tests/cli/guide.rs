//! `forge-broker guide`: the shipped skill, for agents that do not have it.
use crate::support::World;
use std::path::Path;

/// A file of the shipped skill, as it is on disk.
fn shipped(file: &str) -> String {
    let skill = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills/forge-broker");
    std::fs::read_to_string(skill.join(file)).unwrap()
}

#[test]
fn it_prints_the_skill_without_its_frontmatter() {
    let guide = World::without_daemon().person().run(&["guide"]).ok();
    assert!(guide.starts_with("# Broker\n"), "{guide}");
    let skill = shipped("SKILL.md");
    let frontmatter = skill.strip_suffix(&guide).expect("the rest of the skill");
    let lines: Vec<&str> = frontmatter.lines().collect();
    assert_eq!(lines[..2], ["---", "name: forge-broker"]);
    assert!(lines[2].starts_with("description: "), "{frontmatter}");
    assert_eq!(lines[3..], ["---", ""]);
}

#[test]
fn it_prints_the_spawn_part() {
    let guide = World::without_daemon()
        .person()
        .run(&["guide", "spawn"])
        .ok();
    assert!(guide.starts_with("# Spawning\n"), "{guide}");
    assert_eq!(guide, shipped("SPAWN.md"));
}

#[test]
fn it_needs_neither_a_daemon_nor_an_identity_nor_a_home() {
    let world = World::without_daemon();
    let nobody = world
        .person()
        .without_env("HOME")
        .without_env("FORGE_BROKER_DIR");
    for args in [&["guide"][..], &["guide", "spawn"]] {
        let guide = nobody.run(args).ok();
        assert_eq!(world.claude("s1").run(args).ok(), guide);
        assert_eq!(world.person().env("AI_AGENT", "x").run(args).ok(), guide);
    }
    let usage = nobody.run(&["guide", "nonsense"]).failed(2);
    assert!(usage.starts_with("usage: "), "{usage}");
}

#[test]
fn help_points_agents_to_it() {
    let help = World::without_daemon().person().run(&["--help"]).ok();
    assert!(
        help.contains("Agents: run forge-broker guide first."),
        "{help}"
    );
}
