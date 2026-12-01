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
        &["agents", "one", "two"],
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
fn the_version_names_commit_protocol_and_schema() {
    let world = World::without_daemon();
    let version = world.person().run(&["--version"]).ok();
    let words: Vec<&str> = version.split_whitespace().collect();
    assert_eq!(
        [words[0], words[2], words[4]],
        ["broker", "protocol", "schema"]
    );
    assert_eq!([words[3], words[5]], ["1", "1"]);
    assert_eq!(words.len(), 6, "{version}");
    // Without Git the commit is unknown, which is not this repository's case.
    assert!(words[1].len() == 7 && words[1].bytes().all(|byte| byte.is_ascii_hexdigit()));
}
