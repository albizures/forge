//! forge-crew stands alone: it depends on no other workspace member except the Tool Contract's
//! crate and the identity crate, no member depends on it, and nothing it says names forge-broker
//! (crew ADR-0003).
#![cfg(unix)]
use serde_json::{Value, json};
use std::process::Command;

/// The workspace members forge-crew may depend on.
const ALLOWED: [&str; 2] = ["forge-tool-contract", "forge-identity"];

/// The Tool crew never names.
const BROKER: &str = "forge-broker";

/// Dependencies, in either direction, between forge-crew and another workspace member.
fn dependencies_across(metadata: &Value) -> Vec<String> {
    let packages = metadata["packages"].as_array().unwrap();
    let names: Vec<&str> = packages
        .iter()
        .map(|package| package["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"forge-crew") && names.len() > 1,
        "{names:?}"
    );
    let mut found = Vec::new();
    for package in packages {
        let dependent = package["name"].as_str().unwrap();
        for dependency in package["dependencies"].as_array().unwrap() {
            // A package's own name, whatever it is renamed to and whatever target it is for.
            let name = dependency["name"].as_str().unwrap();
            let crosses = (dependent == "forge-crew") != (name == "forge-crew");
            let allowed = dependent == "forge-crew" && ALLOWED.contains(&name);
            if crosses && !allowed && names.contains(&name) {
                found.push(format!("{dependent} depends on {name}"));
            }
        }
    }
    found
}

#[test]
fn forge_crew_and_the_other_members_do_not_depend_on_each_other() {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--offline", "--format-version=1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(dependencies_across(&metadata), Vec::<String>::new());
}

#[test]
fn a_dependency_in_either_direction_is_found() {
    let workspace = |tool: &str, forge: &str| {
        json!({"packages": [
            {"name": "forge-crew", "dependencies": [{"name": tool}]},
            {"name": "forge-app", "dependencies": [{"name": forge}]},
            {"name": "forge-broker", "dependencies": [{"name": "forge-identity"}]},
            {"name": "forge-identity", "dependencies": [{"name": "serde"}]},
            {"name": "forge-tool-contract", "dependencies": [{"name": "serde"}]},
        ]})
    };
    assert!(dependencies_across(&workspace("serde", "serde")).is_empty());
    assert!(dependencies_across(&workspace("forge-tool-contract", "serde")).is_empty());
    assert!(dependencies_across(&workspace("forge-identity", "serde")).is_empty());
    assert_eq!(
        dependencies_across(&workspace("forge-app", "serde")),
        ["forge-crew depends on forge-app"]
    );
    assert_eq!(
        dependencies_across(&workspace("serde", "forge-crew")),
        ["forge-app depends on forge-crew"]
    );
    assert_eq!(
        dependencies_across(&workspace(BROKER, "serde")),
        ["forge-crew depends on forge-broker"]
    );
    let mut backwards = workspace("serde", "serde");
    backwards["packages"][3]["dependencies"] = json!([{"name": "forge-crew"}]);
    assert_eq!(
        dependencies_across(&backwards),
        ["forge-identity depends on forge-crew"]
    );
}

#[test]
fn the_binary_never_names_forge_broker() {
    let binary = std::fs::read(env!("CARGO_BIN_EXE_forge-crew")).unwrap();
    let contains = |text: &str| {
        binary
            .windows(text.len())
            .any(|window| window == text.as_bytes())
    };
    // The search finds what is there: the binary's own name.
    assert!(contains("forge-crew"));
    assert!(!contains(BROKER), "the forge-crew binary contains {BROKER}");
}

/// Runs `forge-crew <path> --help`.
fn help(path: &[String]) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_forge-crew"))
        .args(path)
        .arg("--help")
        .env_clear()
        .output()
        .unwrap();
    assert!(output.status.success(), "{path:?}: {output:?}");
    String::from_utf8(output.stdout).unwrap()
}

/// The subcommands a help text lists under `Commands:`, without `help`.
fn subcommands(help: &str) -> Vec<String> {
    help.lines()
        .skip_while(|line| *line != "Commands:")
        .skip(1)
        .take_while(|line| line.starts_with("  "))
        .filter_map(|line| line.split_whitespace().next())
        .filter(|name| *name != "help")
        .map(str::to_owned)
        .collect()
}

#[test]
fn no_help_text_names_forge_broker() {
    let mut pending = vec![Vec::<String>::new()];
    let mut seen = 0;
    while let Some(path) = pending.pop() {
        let text = help(&path);
        assert!(!text.contains(BROKER), "forge-crew {path:?} --help: {text}");
        seen += 1;
        for name in subcommands(&text) {
            pending.push([path.clone(), vec![name]].concat());
        }
    }
    // The top, identity, its key and rotate, daemon, its run and status, contract, its identity
    // and restore.
    assert!(seen >= 10, "only {seen} help texts");
}
