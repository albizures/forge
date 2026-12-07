//! Workspace management and selection through the CLI and the daemon.
use crate::support::World;
use std::path::Path;

#[test]
fn workspace_management_and_selection_round_trip_through_cli_and_daemon() {
    let world = World::new();
    let root = world.root().join("personal");
    std::fs::create_dir_all(&root).unwrap();
    let run = |args: &[&str], cwd: &Path| {
        world
            .person()
            .in_directory(cwd)
            .command(&[&["workspace"], args, &["--json"]].concat())
            .output()
            .unwrap()
    };
    let output = run(
        &[
            "add",
            "personal",
            "--root",
            root.to_str().unwrap(),
            "--name",
            "Personal",
        ],
        Path::new("/"),
    );
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["id"], "personal");
    let output = run(&["here"], &root);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let output = run(&["show", "--workspace", "personal"], Path::new("/"));
    assert!(output.status.success());
    let output = run(&["show"], Path::new("/"));
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--workspace"));
    let output = run(&["rename", "personal", "New name"], Path::new("/"));
    assert!(output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["name"], "New name");
    let output = run(&["list"], Path::new("/"));
    assert!(output.status.success());
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value.as_array().unwrap().len(), 1);
    let output = run(
        &["rename", "personal", "Rejected", "--workspace", "other"],
        Path::new("/"),
    );
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("conflict"));
    let output = run(&["show", "--workspace", "personal"], Path::new("/"));
    let value: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(value["name"], "New name");
    assert_eq!(
        value["root"],
        root.canonicalize().unwrap().to_str().unwrap()
    );
    let output = run(&["remove", "personal"], Path::new("/"));
    assert!(output.status.success());
    assert!(root.is_dir());
}
