//! The first setup block of the Workspaces guide runs as written against a real daemon.
use crate::support::{World, repository};

#[test]
fn documented_local_planning_setup_works_without_dispatch_configuration() {
    let world = World::new();
    let workspace = world.root().join("personal");
    let project = workspace.join("api");
    repository(&project);
    let caller = world.person().in_directory(world.root());

    // Execute the actual first setup block, substituting its root and requesting JSON.
    // Running outside the registered Workspace also checks explicit routing.
    let guide = include_str!("../../../../../docs/workspaces.md");
    let block = guide
        .split("```sh\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    let mut results = Vec::new();
    for line in block.lines().filter(|line| !line.trim().is_empty()) {
        let mut args = shlex::split(line).unwrap();
        assert_eq!(args.remove(0), "forge");
        for arg in &mut args {
            *arg = arg.replace("/repos/personal", workspace.to_str().unwrap());
        }
        let is_registration = args.first().is_some_and(|arg| arg == "add");
        if !is_registration && !args.iter().any(|arg| arg == "--json") {
            args.push("--json".into());
        }
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let output = caller.command(&args).output().unwrap();
        assert!(
            output.status.success(),
            "{line}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        results.push(if is_registration {
            serde_json::Value::Null
        } else {
            serde_json::from_slice::<serde_json::Value>(&output.stdout).unwrap()
        });
    }
    assert_eq!(results.len(), 7);
    assert_eq!(results[0]["id"], "personal");
    assert_eq!(results[1][0]["id"], "personal");
    assert_eq!(
        results[2]["root"],
        workspace.canonicalize().unwrap().to_str().unwrap()
    );
    assert_eq!(results[4]["reference"], "personal/api");
    assert_eq!(results[5]["workspace_id"], "personal");
    assert_eq!(results[5]["record_type"], "spec");
    let ready = results[6]["records"].as_array().unwrap();
    assert_eq!(ready.len(), 1);
    assert_eq!(ready[0]["record"]["id"], results[5]["id"]);
    assert_eq!(ready[0]["record"]["workspace_id"], "personal");
    assert!(!workspace.join(".forge/worktrees").exists());
}
