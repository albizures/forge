//! `help --all` prints the whole command tree without contacting a daemon.
use crate::support::World;
use std::process::Output;

/// Runs the real CLI with no daemon anywhere.
fn forge(args: &[&str]) -> Output {
    World::without_daemon()
        .person()
        .env("XDG_CONFIG_HOME", "/nonexistent/config")
        .env("XDG_DATA_HOME", "/nonexistent/data")
        .command(args)
        .output()
        .unwrap()
}

fn help(args: &[&str]) -> String {
    let output = forge(args);
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn full_recursive_help_contains_leaf_details_and_inherited_flags_offline() {
    let output = help(&["help", "--all"]);
    assert!(output.starts_with("=== forge-records ==="));
    assert!(output.contains("=== forge-records record list ==="));
    assert!(output.contains("=== forge-records workspace"));
    assert!(!output.contains("=== forge-records help"));
    assert!(!output.contains("=== forge-records worktree"));
    assert!(output.contains("=== forge-records project edit ==="));
    assert!(!output.contains("=== forge-records project setup-hook"));
    let leaf = help(&["help", "record", "list", "--all"]);
    assert!(leaf.contains("Usage: forge-records record list"));
    assert!(leaf.contains("--workspace"));
    assert!(leaf.contains("--status"));
    assert!(output.contains(&leaf));
    assert_eq!(output, help(&["help", "--all"]));
}

#[test]
fn subtree_nested_and_leaf_paths_are_bounded() {
    let output = help(&["help", "workspace", "--all"]);
    assert!(output.starts_with("=== forge-records workspace ==="));
    assert!(output.contains("=== forge-records workspace list ==="));
    assert!(!output.contains("=== forge-records record"));
    let nested = help(&["help", "record", "check", "--all"]);
    assert!(nested.starts_with("=== forge-records record check ==="));
    assert!(nested.contains("=== forge-records record check add ==="));
    assert!(!nested.contains("=== forge-records record finding"));
    let leaf = help(&["help", "record", "list", "--all"]);
    assert_eq!(leaf.matches("=== forge-records").count(), 1);
}

#[test]
fn ordinary_help_remains_equivalent() {
    for path in [vec![], vec!["workspace"], vec!["record", "check", "add"]] {
        let mut ordinary = path.clone();
        ordinary.push("--help");
        let mut command = vec!["help"];
        command.extend(path);
        assert_eq!(help(&ordinary), help(&command));
    }
    help(&["workspace", "help", "list"]);
}

#[test]
fn invalid_requests_fail_without_partial_output() {
    for args in [
        vec!["help", "missing-command", "--all"],
        vec!["help", "workspace", "missing-command", "--all"],
        vec!["help", "record", "list", "--all", "--status", "open"],
        vec!["help", "record", "list", "extra", "--all"],
    ] {
        let output = forge(&args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty());
        assert!(
            String::from_utf8_lossy(&output.stderr).starts_with("forge-records: usage: "),
            "{output:?}"
        );
    }
}

#[test]
fn workspace_selectors_are_parsed_but_never_resolved() {
    let expected = help(&["help", "workspace", "--all"]);
    for args in [
        vec!["--workspace", "nonexistent", "help", "workspace", "--all"],
        vec!["help", "workspace", "--all", "--workspace", "nonexistent"],
    ] {
        assert_eq!(help(&args), expected);
    }
}

#[test]
fn worktree_and_setup_hook_commands_are_unknown() {
    for args in [
        vec!["worktree", "list"],
        vec!["worktree", "create", "42", "--base", "main"],
        vec!["project", "setup-hook", "show", "--project", "alpha"],
        vec!["help", "worktree", "--all"],
        vec!["help", "project", "setup-hook", "--all"],
    ] {
        let output = forge(&args);
        assert_eq!(output.status.code(), Some(2), "{output:?}");
        assert!(output.stdout.is_empty(), "{output:?}");
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(
            stderr.contains("unrecognized subcommand") || stderr.contains("unrecognized command"),
            "{stderr}"
        );
    }
}
