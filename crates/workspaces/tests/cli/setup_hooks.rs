//! Setup Hooks: the CLI runs a Project's hook in each new Managed Worktree, in the caller's own
//! environment, and the worktree is `ready` only once it succeeded.
use crate::support::{Caller, World, arg, git, repository};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fmt::Write as _,
    path::{Path, PathBuf},
};

/// A Workspace `factory` with the Project `forge`, whose Repository has an `origin` and the
/// branch `old`, and has this Setup Hook.
fn factory(world: &World, hook: &str) -> (PathBuf, PathBuf) {
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    world.remote(&forge);
    git(&forge, &["branch", "old", "HEAD"]);
    world
        .person()
        .in_directory(&root)
        .run(&["project", "add", "forge", "forge", "--setup-hook", hook])
        .ok();
    (root, forge)
}

fn worktree_path(root: &Path, id: &str) -> PathBuf {
    root.join(".forge-workspaces/forge").join(id)
}

fn state(person: &Caller, id: &str) -> Value {
    person.json(&["worktree", "info", "forge", id])["worktree"]["state"].clone()
}

/// The names `export -p` printed, as `sh` prints them: `export NAME=value` or `export NAME`.
fn exported_names(printed: &str) -> Vec<String> {
    printed
        .lines()
        .filter_map(|line| line.strip_prefix("export "))
        .map(|rest| rest.split('=').next().unwrap().to_owned())
        .collect()
}

/// Writes the hook's working directory, its variables and every exported name into `out`, with
/// nothing but the shell's own builtins: the caller's `PATH` holds no programs.
fn reporting_hook(out: &Path) -> String {
    let out = arg(out);
    let names = [
        "FORGE_WORKSPACES_WORKSPACE",
        "FORGE_WORKSPACES_PROJECT",
        "FORGE_WORKSPACES_SLUG",
        "FORGE_WORKSPACES_WORKTREE_ID",
        "FORGE_WORKSPACES_WORKTREE_PATH",
        "FORGE_WORKSPACES_REPOSITORY_PATH",
        "FORGE_WORKSPACES_BRANCH",
        "FORGE_WORKSPACES_BASE",
        "CALLER_ONLY",
    ];
    let mut hook = format!(
        "out='{out}'; pwd > \"$out.cwd\"; export -p > \"$out.exported\"; : > \"$out.vars\""
    );
    for name in names {
        write!(
            hook,
            "; printf '%s=%s\\n' {name} \"${{{name}-unset}}\" >> \"$out.vars\""
        )
        .unwrap();
    }
    hook
}

fn read(out: &Path, suffix: &str) -> String {
    let mut path = out.as_os_str().to_owned();
    path.push(suffix);
    std::fs::read_to_string(path).unwrap()
}

fn vars(out: &Path) -> BTreeMap<String, String> {
    read(out, ".vars")
        .lines()
        .map(|line| {
            let (name, value) = line.split_once('=').unwrap();
            (name.to_owned(), value.to_owned())
        })
        .collect()
}

#[test]
fn the_hook_runs_in_the_new_worktree_with_its_variables_and_the_callers_environment() {
    let world = World::new();
    let out = world.root().join("hook");
    let (root, forge) = factory(&world, &reporting_hook(&out));
    let person = world
        .person()
        .in_directory(&root)
        .env("CALLER_ONLY", "from the caller");
    // An existing branch, so no --base.
    let (stdout, _) = person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "old", "--json",
        ])
        .succeeded();
    let created: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(created["worktree"]["state"], "ready");
    assert_eq!(created["created"], true);
    let path = worktree_path(&root, "t1");
    assert_eq!(read(&out, ".cwd"), format!("{}\n", arg(&path)));
    let expected = |id: &str, branch: &str, base: &str| {
        BTreeMap::from(
            [
                ("FORGE_WORKSPACES_WORKSPACE", "factory"),
                ("FORGE_WORKSPACES_PROJECT", "factory/forge"),
                ("FORGE_WORKSPACES_SLUG", "forge"),
                ("FORGE_WORKSPACES_WORKTREE_ID", id),
                (
                    "FORGE_WORKSPACES_WORKTREE_PATH",
                    arg(&worktree_path(&root, id)),
                ),
                ("FORGE_WORKSPACES_REPOSITORY_PATH", arg(&forge)),
                ("FORGE_WORKSPACES_BRANCH", branch),
                ("FORGE_WORKSPACES_BASE", base),
                ("CALLER_ONLY", "from the caller"),
            ]
            .map(|(name, value)| (name.to_owned(), value.to_owned())),
        )
    };
    assert_eq!(vars(&out), expected("t1", "old", ""));
    // No Forge variable but the eight and the caller's own FORGE_WORKSPACES_DIR: none of the old
    // forge's hook variables.
    let exported = exported_names(&read(&out, ".exported"));
    let forge_names: Vec<&String> = exported
        .iter()
        .filter(|name| name.starts_with("FORGE_"))
        .collect();
    assert_eq!(
        forge_names,
        [
            "FORGE_WORKSPACES_BASE",
            "FORGE_WORKSPACES_BRANCH",
            "FORGE_WORKSPACES_DIR",
            "FORGE_WORKSPACES_PROJECT",
            "FORGE_WORKSPACES_REPOSITORY_PATH",
            "FORGE_WORKSPACES_SLUG",
            "FORGE_WORKSPACES_WORKSPACE",
            "FORGE_WORKSPACES_WORKTREE_ID",
            "FORGE_WORKSPACES_WORKTREE_PATH",
        ],
        "{exported:?}"
    );
    // A new branch has its base.
    person
        .run(&[
            "worktree",
            "create",
            "forge",
            "t2",
            "--branch",
            "feat/t2",
            "--base",
            "origin/main",
        ])
        .succeeded();
    assert_eq!(vars(&out), expected("t2", "feat/t2", "origin/main"));
    assert_eq!(
        read(&out, ".cwd"),
        format!("{}\n", arg(&worktree_path(&root, "t2")))
    );
}

#[test]
fn hook_output_goes_to_standard_error_and_never_into_the_json() {
    let world = World::new();
    let (root, _) = factory(&world, "echo to-stdout; echo to-stderr >&2");
    let person = world.person().in_directory(&root);
    let (stdout, stderr) = person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "old", "--json",
        ])
        .succeeded();
    let created: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(created["worktree"]["state"], "ready");
    assert!(stderr.contains("to-stdout\n"), "{stderr}");
    assert!(stderr.contains("to-stderr\n"), "{stderr}");
    let (stdout, stderr) = person
        .run(&[
            "worktree", "create", "forge", "t2", "--branch", "b2", "--base", "main",
        ])
        .succeeded();
    assert_eq!(
        stdout,
        format!(
            "created Managed Worktree factory/forge t2 at {} on branch b2\n",
            arg(&worktree_path(&root, "t2"))
        )
    );
    assert!(stderr.contains("to-stdout\n"), "{stderr}");
}

#[test]
fn a_failing_hook_leaves_the_worktree_hook_pending_until_a_rerun_succeeds() {
    let world = World::new();
    let marker = world.root().join("ran");
    let (root, forge) = factory(&world, "echo setting up; exit 3");
    let person = world.person().in_directory(&root);
    let create = [
        "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main",
    ];
    let message = "the Setup Hook of the Project factory/forge failed in the Managed Worktree t1 (exit status: 3). It stays hook-pending; fix the hook and run create again.";
    // The hook's output comes first on standard error; standard output holds only the error.
    let ran = person.run(&[&create[..], &["--json"]].concat());
    assert_eq!(ran.code, 1, "{ran:?}");
    assert_eq!(
        serde_json::from_str::<Value>(&ran.stdout).unwrap(),
        json!({"error": {"word": "setup-hook-failed", "message": message}})
    );
    assert!(
        ran.stderr.starts_with(&format!(
            "setting up\nforge-workspaces: setup-hook-failed: {message}\n"
        )),
        "{ran:?}"
    );
    let failed = person.run(&create);
    assert_eq!(failed.code, 1, "{failed:?}");
    assert_eq!(failed.stdout, "");
    assert_eq!(
        failed.stderr,
        "setting up\n\
         forge-workspaces: setup-hook-failed: the Setup Hook of the Project factory/forge failed in the Managed Worktree t1 (exit status: 3). It stays hook-pending; fix the hook and run create again.\n\
         hint: forge-workspaces worktree create factory/forge t1 --branch b1\n"
    );
    assert_eq!(state(&person, "t1"), "hook-pending");
    let path = worktree_path(&root, "t1");
    std::fs::write(path.join("work.txt"), "kept").unwrap();

    // Another branch is refused before the hook runs.
    person
        .run(&[
            "project",
            "edit",
            "forge",
            "--setup-hook",
            &format!(": > '{}'", arg(&marker)),
        ])
        .ok();
    assert_eq!(
        person
            .run(&[
                "worktree", "create", "forge", "t1", "--branch", "b2", "--json"
            ])
            .refused_json(1, "branch-mismatch"),
        "the Managed Worktree factory/forge t1 has the branch b1 at its HEAD, not b2."
    );
    assert!(!marker.exists());
    assert_eq!(state(&person, "t1"), "hook-pending");

    // The fixed hook runs on a rerun, the same command included, in the worktree as it was.
    let (stdout, _) = person.run(&[&create[..], &["--json"]].concat()).succeeded();
    let rerun: Value = serde_json::from_str(&stdout).unwrap();
    assert_eq!(rerun["worktree"]["state"], "ready");
    assert_eq!(rerun["created"], false);
    assert!(marker.exists());
    assert_eq!(state(&person, "t1"), "ready");
    assert_eq!(
        std::fs::read_to_string(path.join("work.txt")).unwrap(),
        "kept"
    );
    assert_eq!(git(&forge, &["branch", "--list", "b2"]), "");
    // Once ready, a rerun runs no hook.
    std::fs::remove_file(&marker).unwrap();
    person
        .run(&["worktree", "create", "forge", "t1", "--branch", "b1"])
        .ok();
    assert!(!marker.exists());
}

#[test]
fn no_hook_stops_at_hook_pending_and_a_project_without_a_hook_is_ready_at_once() {
    let world = World::new();
    let marker = world.root().join("ran");
    let (root, _) = factory(&world, &format!(": > '{}'", arg(&marker)));
    let person = world.person().in_directory(&root);
    let created = person.json(&[
        "worktree",
        "create",
        "forge",
        "t1",
        "--branch",
        "old",
        "--no-hook",
    ]);
    assert_eq!(created["worktree"]["state"], "hook-pending");
    assert!(!marker.exists());
    assert_eq!(
        person
            .run(&[
                "worktree",
                "create",
                "forge",
                "t1",
                "--branch",
                "old",
                "--no-hook"
            ])
            .ok(),
        format!(
            "Managed Worktree factory/forge t1 already exists at {} on branch old (hook-pending)\n",
            arg(&worktree_path(&root, "t1"))
        )
    );
    assert!(!marker.exists());
    assert_eq!(state(&person, "t1"), "hook-pending");
    // Without --no-hook the hook runs.
    let (stdout, _) = person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "old", "--json",
        ])
        .succeeded();
    assert_eq!(
        serde_json::from_str::<Value>(&stdout).unwrap()["worktree"]["state"],
        "ready"
    );
    assert!(marker.exists());

    // A Project without a hook: ready at once, --no-hook or not.
    repository(&root.join("tools"));
    person.run(&["project", "add", "tools", "tools"]).ok();
    for (id, extra) in [("t1", &[][..]), ("t2", &["--no-hook"][..])] {
        let created = person.json(
            &[
                &[
                    "worktree", "create", "tools", id, "--branch", id, "--base", "main",
                ][..],
                extra,
            ]
            .concat(),
        );
        assert_eq!(created["worktree"]["state"], "ready");
    }
}

#[test]
fn a_hook_pending_worktree_whose_project_lost_its_hook_becomes_ready_on_a_rerun() {
    let world = World::new();
    let (root, _) = factory(&world, "exit 1");
    let person = world.person().in_directory(&root);
    person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "old", "--json",
        ])
        .refused_json(1, "setup-hook-failed");
    person
        .run(&["project", "edit", "forge", "--clear-setup-hook"])
        .ok();
    assert_eq!(
        person.json(&["worktree", "create", "forge", "t1", "--branch", "old"]),
        json!({
            "worktree": {
                "project": "factory/forge",
                "workspace": "factory",
                "slug": "forge",
                "id": "t1",
                "path": arg(&worktree_path(&root, "t1")),
                "state": "ready",
                "branch": "old",
                "safety": {
                    "facts": ["clean", "head-in-remote-branch"],
                    "blockers": [],
                    "removable": true,
                },
            },
            "created": false,
        })
    );
}

#[test]
fn a_caller_killed_while_its_hook_runs_leaves_the_worktree_hook_pending() {
    use std::io::{BufRead, BufReader};
    let world = World::new();
    let (root, _) = factory(&world, "echo started $$; exec /bin/sleep 60");
    let person = world.person().in_directory(&root);
    let mut cli = person
        .command(&["worktree", "create", "forge", "t1", "--branch", "old"])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut started = String::new();
    BufReader::new(cli.stderr.take().unwrap())
        .read_line(&mut started)
        .unwrap();
    let hook: i32 = started
        .trim()
        .strip_prefix("started ")
        .unwrap()
        .parse()
        .unwrap();
    cli.kill().unwrap();
    cli.wait().unwrap();
    rustix::process::kill_process(
        rustix::process::Pid::from_raw(hook).unwrap(),
        rustix::process::Signal::KILL,
    )
    .unwrap();
    assert_eq!(state(&person, "t1"), "hook-pending");
}

#[test]
fn a_process_the_hook_leaves_running_does_not_hold_create_up() {
    let world = World::new();
    let pid = world.root().join("pid");
    let (root, _) = factory(
        &world,
        &format!("/bin/sleep 60 & echo $! > '{}'; echo done", arg(&pid)),
    );
    let person = world.person().in_directory(&root);
    let started = std::time::Instant::now();
    let (_, stderr) = person
        .run(&["worktree", "create", "forge", "t1", "--branch", "old"])
        .succeeded();
    let took = started.elapsed();
    let sleeping: i32 = std::fs::read_to_string(&pid)
        .unwrap()
        .trim()
        .parse()
        .unwrap();
    rustix::process::kill_process(
        rustix::process::Pid::from_raw(sleeping).unwrap(),
        rustix::process::Signal::KILL,
    )
    .unwrap();
    assert!(took < std::time::Duration::from_secs(30), "{took:?}");
    assert_eq!(stderr, "done\n");
    assert_eq!(state(&person, "t1"), "ready");
}
