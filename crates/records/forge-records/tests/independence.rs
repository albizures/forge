//! The records crates stand alone: grouped by their Tool folder, they depend on no other workspace
//! member except the Tool Contract's crate, no other member depends on them, and the CLI library
//! never depends on the daemon's code.
#![cfg(unix)]
use serde_json::{Value, json};
use std::process::Command;

/// The one workspace member outside the group the records crates may depend on.
const CONTRACT: &str = "forge-tool-contract";

/// The client library, and what it may only use in its tests.
const CLI: &str = "forge-records-cli";
const DAEMON_ONLY: [&str; 2] = ["forge-records-server", "forge-records-store"];

/// Whether a package lives in the records Tool folder.
fn in_records(package: &Value) -> bool {
    package["manifest_path"]
        .as_str()
        .unwrap()
        .contains("/crates/records/")
}

/// Every dependency that breaks the rules.
fn violations(metadata: &Value) -> Vec<String> {
    let packages = metadata["packages"].as_array().unwrap();
    let member = |name: &str| {
        packages
            .iter()
            .find(|package| package["name"] == name)
            .map(in_records)
    };
    let records: Vec<&str> = packages
        .iter()
        .filter(|package| in_records(package))
        .map(|package| package["name"].as_str().unwrap())
        .collect();
    assert!(
        records.contains(&CLI) && records.len() < packages.len(),
        "{records:?}"
    );
    let mut found = Vec::new();
    for package in packages {
        let dependent = package["name"].as_str().unwrap();
        let inside = in_records(package);
        for dependency in package["dependencies"].as_array().unwrap() {
            // A package's own name, whatever it is renamed to and whatever target it is for.
            let name = dependency["name"].as_str().unwrap();
            let Some(dependency_inside) = member(name) else {
                continue;
            };
            let allowed = if inside {
                dependency_inside || name == CONTRACT
            } else {
                !dependency_inside
            };
            if !allowed {
                found.push(format!("{dependent} depends on {name}"));
            }
            let normal = dependency["kind"].is_null();
            if dependent == CLI && normal && DAEMON_ONLY.contains(&name) {
                found.push(format!("{dependent} depends on {name} outside its tests"));
            }
        }
    }
    found
}

#[test]
fn the_records_crates_and_the_other_members_do_not_depend_on_each_other() {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--offline", "--format-version=1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(violations(&metadata), Vec::<String>::new());
}

#[test]
fn a_forbidden_dependency_is_found() {
    let package = |name: &str, folder: &str, dependencies: Value| {
        json!({
            "name": name,
            "manifest_path": format!("/forge/crates/{folder}/Cargo.toml"),
            "dependencies": dependencies,
        })
    };
    let normal = |name: &str| json!({"name": name, "kind": null});
    let dev = |name: &str| json!({"name": name, "kind": "dev"});
    let workspace = |cli: Value, broker: Value| {
        json!({"packages": [
            package("forge-records-app", "records/app", json!([normal("serde")])),
            package("forge-records-store", "records/store", json!([normal("forge-records-app")])),
            package("forge-records-rpc", "records/rpc", json!([normal("forge-records-app"), normal(CONTRACT)])),
            package("forge-records-server", "records/server", json!([normal("forge-records-store"), normal(CONTRACT)])),
            package(CLI, "records/cli", cli),
            package("forge-records", "records/forge-records", json!([normal(CLI), normal("forge-records-server")])),
            package("forge-broker", "broker", broker),
            package(CONTRACT, "tool-contract", json!([normal("serde")])),
        ]})
    };
    let cli = || json!([normal("forge-records-rpc"), dev("forge-records-server")]);
    let broker = || json!([normal(CONTRACT)]);
    assert!(violations(&workspace(cli(), broker())).is_empty());

    // The CLI library may use the daemon's crates only in its tests.
    for daemon in DAEMON_ONLY {
        let cli = json!([normal("forge-records-rpc"), normal(daemon)]);
        assert_eq!(
            violations(&workspace(cli, broker())),
            [format!("{CLI} depends on {daemon} outside its tests")]
        );
    }
    // A records crate depends on another Tool.
    let other_tool = json!([normal("forge-records-rpc"), normal("forge-broker")]);
    assert_eq!(
        violations(&workspace(other_tool, broker())),
        [format!("{CLI} depends on forge-broker")]
    );
    // Another member depends on a records crate, in any kind of dependency.
    let broker = json!([normal(CONTRACT), dev("forge-records-rpc")]);
    assert_eq!(
        violations(&workspace(cli(), broker)),
        ["forge-broker depends on forge-records-rpc"]
    );
}
