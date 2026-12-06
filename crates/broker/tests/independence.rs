//! The broker and Forge are independent: neither depends on the other. The broker depends on
//! the Tool Contract's crate, which every Tool shares.
#![cfg(unix)]
use serde_json::{Value, json};
use std::process::Command;

/// The one workspace member the broker may depend on.
const CONTRACT: &str = "forge-tool-contract";

/// Dependencies, in either direction, between the broker and another workspace member other than
/// the Tool Contract's crate.
fn dependencies_across(metadata: &Value) -> Vec<String> {
    let packages = metadata["packages"].as_array().unwrap();
    let names: Vec<&str> = packages
        .iter()
        .map(|package| package["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"forge-broker") && names.len() > 1,
        "{names:?}"
    );
    let mut found = Vec::new();
    for package in packages {
        let dependent = package["name"].as_str().unwrap();
        for dependency in package["dependencies"].as_array().unwrap() {
            // A package's own name, whatever it is renamed to and whatever target it is for.
            let name = dependency["name"].as_str().unwrap();
            let crosses = (dependent == "forge-broker") != (name == "forge-broker");
            let contract = dependent == CONTRACT || name == CONTRACT;
            if crosses && !contract && names.contains(&name) {
                found.push(format!("{dependent} depends on {name}"));
            }
        }
    }
    found
}

#[test]
fn the_broker_and_forge_do_not_depend_on_each_other() {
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
    let workspace = |broker: &str, forge: &str| {
        json!({"packages": [
            {"name": "forge-broker", "dependencies": [{"name": broker}]},
            {"name": "forge-app", "dependencies": [{"name": forge}]},
            {"name": "forge-cli", "dependencies": [{"name": "forge-app"}]},
            {"name": "forge-tool-contract", "dependencies": [{"name": "serde"}]},
        ]})
    };
    assert!(dependencies_across(&workspace("serde", "serde")).is_empty());
    assert_eq!(
        dependencies_across(&workspace("forge-app", "serde")),
        ["forge-broker depends on forge-app"]
    );
    assert_eq!(
        dependencies_across(&workspace("serde", "forge-broker")),
        ["forge-app depends on forge-broker"]
    );
    assert!(dependencies_across(&workspace(CONTRACT, "serde")).is_empty());
}
