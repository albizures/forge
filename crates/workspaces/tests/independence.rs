//! forge-workspaces stands alone: it depends on no other workspace member except the Tool
//! Contract's crate, and no member depends on it.
#![cfg(unix)]
use serde_json::{Value, json};
use std::process::Command;

/// The one workspace member forge-workspaces may depend on.
const CONTRACT: &str = "forge-tool-contract";

/// Dependencies, in either direction, between forge-workspaces and another workspace member.
fn dependencies_across(metadata: &Value) -> Vec<String> {
    let packages = metadata["packages"].as_array().unwrap();
    let names: Vec<&str> = packages
        .iter()
        .map(|package| package["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"forge-workspaces") && names.len() > 1,
        "{names:?}"
    );
    let mut found = Vec::new();
    for package in packages {
        let dependent = package["name"].as_str().unwrap();
        for dependency in package["dependencies"].as_array().unwrap() {
            // A package's own name, whatever it is renamed to and whatever target it is for.
            let name = dependency["name"].as_str().unwrap();
            let crosses = (dependent == "forge-workspaces") != (name == "forge-workspaces");
            let allowed = dependent == "forge-workspaces" && name == CONTRACT;
            if crosses && !allowed && names.contains(&name) {
                found.push(format!("{dependent} depends on {name}"));
            }
        }
    }
    found
}

#[test]
fn forge_workspaces_and_the_other_members_do_not_depend_on_each_other() {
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
            {"name": "forge-workspaces", "dependencies": [{"name": tool}]},
            {"name": "forge-app", "dependencies": [{"name": forge}]},
            {"name": "forge-cli", "dependencies": [{"name": "forge-app"}]},
            {"name": "forge-broker", "dependencies": [{"name": CONTRACT}]},
            {"name": CONTRACT, "dependencies": [{"name": "serde"}]},
        ]})
    };
    assert!(dependencies_across(&workspace("serde", "serde")).is_empty());
    assert!(dependencies_across(&workspace(CONTRACT, "serde")).is_empty());
    assert_eq!(
        dependencies_across(&workspace("forge-app", "serde")),
        ["forge-workspaces depends on forge-app"]
    );
    assert_eq!(
        dependencies_across(&workspace("serde", "forge-workspaces")),
        ["forge-app depends on forge-workspaces"]
    );
    // Another Tool is a member like any other, and the contract crate may not depend back.
    assert_eq!(
        dependencies_across(&workspace("forge-broker", "serde")),
        ["forge-workspaces depends on forge-broker"]
    );
    let mut backwards = workspace("serde", "serde");
    backwards["packages"][4]["dependencies"] = json!([{"name": "forge-workspaces"}]);
    assert_eq!(
        dependencies_across(&backwards),
        ["forge-tool-contract depends on forge-workspaces"]
    );
}
