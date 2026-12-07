//! Project registration and selection through the CLI, with the daemon's real git inspector.
use crate::support::{World, git, repository, runtime};
use forge_records_rpc::ProjectApiClient;
use std::{path::Path, process::Output};

fn success(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}
fn rejected(output: Output, diagnostic: &str) {
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(
        !output.status.success(),
        "unexpected success: {}",
        String::from_utf8_lossy(&output.stdout)
    );
    assert!(stderr.contains(diagnostic), "{stderr}");
}

#[test]
#[allow(clippy::too_many_lines)]
fn workspace_project_registration_and_selection_use_the_real_git_inspector() {
    let world = World::new();
    let fixture = world.root();
    let one = fixture.join("one");
    let nested = one.join("tools");
    let two = fixture.join("two");
    let api = two.join("api");
    repository(&one);
    repository(&nested);
    repository(&api);
    let run = |args: &[&str], cwd: &Path| {
        world
            .person()
            .in_directory(cwd)
            .command(args)
            .output()
            .unwrap()
    };
    for (id, root) in [("one", &one), ("two", &two)] {
        success(run(
            &["workspace", "add", id, "--root", root.to_str().unwrap()],
            &fixture,
        ));
    }
    success(run(&["add", "project", ".", "api"], &one));
    success(run(&["add", "project", ".", "tools"], &nested));
    success(run(
        &[
            "add",
            "project",
            api.to_str().unwrap(),
            "api",
            "--workspace",
            "two",
        ],
        &fixture,
    ));
    let here = |args: &[&str], cwd: &Path| -> serde_json::Value {
        serde_json::from_str(&success(run(args, cwd))).unwrap()
    };
    let selected = here(&["here", "--json"], &nested);
    assert_eq!(selected["reference"], "one/tools");
    assert_eq!(selected["workspace_id"], "one");
    assert_eq!(selected["slug"], "tools");
    assert_eq!(selected["project_root"], nested.to_str().unwrap());
    assert!(selected.get("registered_folder").is_none());
    assert_eq!(
        here(&["here", "--json", "--project", "one/api"], &nested)["reference"],
        "one/api"
    );
    assert_eq!(
        here(&["here", "--json", "--project", "two/api"], &one)["reference"],
        "two/api"
    );
    assert_eq!(
        here(
            &["here", "--json", "--workspace", "two", "--project", "api"],
            &fixture
        )["reference"],
        "two/api"
    );
    rejected(
        run(
            &["here", "--workspace", "one", "--project", "two/api"],
            &nested,
        ),
        "conflict",
    );
    rejected(run(&["here"], &fixture), "--workspace");
    rejected(run(&["here", "--project", "api"], &fixture), "--workspace");
    rejected(run(&["here"], &two), "Project");
    rejected(
        run(
            &["add", "project", api.to_str().unwrap(), "unselected"],
            &fixture,
        ),
        "--workspace",
    );
    rejected(
        run(
            &[
                "add",
                "project",
                api.to_str().unwrap(),
                "two/conflict",
                "--workspace",
                "one",
            ],
            &fixture,
        ),
        "conflict",
    );
    rejected(
        run(
            &[
                "add",
                "project",
                api.to_str().unwrap(),
                "external",
                "--workspace",
                "one",
            ],
            &fixture,
        ),
        "within",
    );
    rejected(
        run(&["add", "project", ".", "duplicate"], &one),
        "already registered",
    );
    let no_remote = one.join("no-remote");
    repository(&no_remote);
    git(&no_remote, &["remote", "remove", "origin"]);
    rejected(
        run(&["add", "project", ".", "no-remote"], &no_remote),
        "origin",
    );
    let descendant = one.join("src");
    std::fs::create_dir_all(&descendant).unwrap();
    rejected(
        run(&["add", "project", ".", "subfolder"], &descendant),
        "main worktree root",
    );
    let reserved = one.join(".forge/worktrees/other/99");
    repository(&reserved);
    rejected(
        run(&["add", "project", ".", "reserved"], &reserved),
        "folder named .forge",
    );
    let metadata = one.join(".forge/tools");
    repository(&metadata);
    rejected(
        run(&["add", "project", ".", "metadata"], &metadata),
        "folder named .forge",
    );
    rejected(run(&["workspace", "remove", "one"], &fixture), "projects");
    assert!(one.join(".git").exists());
    let linked = one.join("manual-linked");
    git(
        &one,
        &["worktree", "add", "-b", "manual", linked.to_str().unwrap()],
    );
    rejected(
        run(&["add", "project", ".", "linked"], &linked),
        "main worktree",
    );

    let spec: serde_json::Value = serde_json::from_str(&success(run(
        &[
            "spec",
            "open",
            "--body",
            "Workspace-owned Spec",
            "--project",
            "one/api",
            "--json",
        ],
        &fixture,
    )))
    .unwrap();
    assert_eq!(spec["project_scope"]["project_slugs"][0], "one/api");
    #[cfg(unix)]
    {
        let alias = fixture.join("alias");
        std::os::unix::fs::symlink(&nested, &alias).unwrap();
        assert_eq!(here(&["here", "--json"], &alias)["reference"], "one/tools");
        rejected(
            run(&["add", "project", ".", "alias"], &alias),
            "already registered",
        );
        std::os::unix::fs::symlink(&api, one.join("escape")).unwrap();
        rejected(run(&["add", "project", "escape", "escape"], &one), "within");
    }
    // The daemon enforces routing independently of the CLI and never resolves
    // client-relative paths against its own process cwd.
    let client = world.client();
    let runtime = runtime();
    let error = runtime
        .block_on(client.register(forge_records_rpc::RegisterProjectRequest {
            folder: api.to_string_lossy().into_owned(),
            slug: "two/conflicting-api".into(),
            workspace: Some("one".into()),
            cwd: fixture.to_string_lossy().into_owned(),
        }))
        .unwrap_err();
    assert!(error.to_string().contains("conflict"));
    let error = runtime
        .block_on(client.register(forge_records_rpc::RegisterProjectRequest {
            folder: ".".into(),
            slug: "relative".into(),
            workspace: Some("one".into()),
            cwd: fixture.to_string_lossy().into_owned(),
        }))
        .unwrap_err();
    assert!(error.to_string().contains("absolute"));
    for project in ["one/relative", "two/conflicting-api"] {
        rejected(run(&["here", "--project", project], &fixture), "");
    }
}
