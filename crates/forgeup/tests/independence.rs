//! forgeup knows the Tool Contract, never a particular Tool: its only
//! workspace dependency is `forge-tool-contract`.
use serde_json::{Value, json};
use std::process::Command;

/// forgeup's dependencies on other workspace members, of any kind and for any target.
fn workspace_dependencies(metadata: &Value) -> Vec<String> {
    let packages = metadata["packages"].as_array().unwrap();
    let names: Vec<&str> = packages
        .iter()
        .map(|package| package["name"].as_str().unwrap())
        .collect();
    assert!(names.contains(&"forgeup") && names.len() > 1, "{names:?}");
    let forgeup = packages
        .iter()
        .find(|package| package["name"] == "forgeup")
        .unwrap();
    let mut found: Vec<String> = forgeup["dependencies"]
        .as_array()
        .unwrap()
        .iter()
        // A package's own name, whatever it is renamed to.
        .map(|dependency| dependency["name"].as_str().unwrap())
        .filter(|name| names.contains(name))
        .map(str::to_owned)
        .collect();
    found.sort();
    found.dedup();
    found
}

#[test]
fn forgeup_depends_only_on_the_tool_contract_crate() {
    let output = Command::new(env!("CARGO"))
        .args(["metadata", "--no-deps", "--offline", "--format-version=1"])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let metadata: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(workspace_dependencies(&metadata), ["forge-tool-contract"]);
}

#[test]
fn any_other_workspace_dependency_is_found() {
    let workspace = |dependencies: &[&str]| {
        let dependencies: Vec<Value> = dependencies
            .iter()
            .map(|name| json!({"name": name}))
            .collect();
        json!({"packages": [
            {"name": "forgeup", "dependencies": dependencies},
            {"name": "forge-tool-contract", "dependencies": []},
            {"name": "forge-app", "dependencies": []},
        ]})
    };
    assert_eq!(
        workspace_dependencies(&workspace(&["serde", "forge-tool-contract"])),
        ["forge-tool-contract"]
    );
    assert_eq!(
        workspace_dependencies(&workspace(&["forge-tool-contract", "forge-app"])),
        ["forge-app", "forge-tool-contract"]
    );
}
