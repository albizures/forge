//! Usage, help and the version.
use crate::support::World;

#[test]
fn wrong_usage_exits_2_on_standard_error() {
    let world = World::without_daemon();
    for args in [
        &[][..],
        &["nonsense"],
        &["register", "--nonsense"],
        &["register", "--name"],
        &["daemon"],
        &["daemon", "run", "--socket", "x"],
        &["participants", "one", "two"],
    ] {
        let usage = world.claude("s1").run(args).failed(2);
        assert!(usage.starts_with("usage: "), "{args:?}: {usage}");
    }
}

#[test]
fn help_is_not_a_failure() {
    let world = World::without_daemon();
    let help = world.person().run(&["register", "--help"]).ok();
    assert!(help.contains("--name"), "{help}");
}

#[test]
fn help_and_usage_name_the_program_forge_broker() {
    let world = World::without_daemon();
    let help = world.person().run(&["--help"]).ok();
    assert!(help.contains("Usage: forge-broker <COMMAND>"), "{help}");
    let help = world.person().run(&["daemon", "run", "--help"]).ok();
    assert!(help.contains("Usage: forge-broker daemon run"), "{help}");
    let usage = world.person().run(&["nonsense"]).failed(2);
    assert!(usage.contains("Usage: forge-broker <COMMAND>"), "{usage}");
}

#[test]
fn the_version_names_version_commit_protocol_and_schema() {
    let world = World::without_daemon();
    let version = world.person().run(&["--version"]).ok();
    let words: Vec<&str> = version.split_whitespace().collect();
    assert_eq!(
        [words[0], words[1], words[3], words[5]],
        ["forge-broker", "0.1.0", "protocol", "schema"]
    );
    assert_eq!([words[4], words[6]], ["4", "3"]);
    assert_eq!(words.len(), 7, "{version}");
    // Without Git the commit is unknown, which is not this repository's case.
    assert!(words[2].len() == 7 && words[2].bytes().all(|byte| byte.is_ascii_hexdigit()));
}
