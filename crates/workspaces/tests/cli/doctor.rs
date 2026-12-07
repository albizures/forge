//! `worktree doctor`: drift in a Workspace, reported with a stable word and a command to run,
//! and nothing changed.
use crate::support::{Fault, GitWrapper, World, arg, git, repository};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

/// A Workspace `factory` with the Project `forge`, whose Repository has an `origin`, and one
/// `ready` Managed Worktree `t1` on a new branch `b1`. Returns the root and the Repository.
fn factory(world: &World) -> (PathBuf, PathBuf) {
    let root = world.workspace("factory");
    let forge = repository(&root.join("forge"));
    world.remote(&forge);
    let person = world.person().in_directory(&root);
    person.run(&["project", "add", "forge", "forge"]).ok();
    person
        .run(&[
            "worktree", "create", "forge", "t1", "--branch", "b1", "--base", "main",
        ])
        .ok();
    (root, forge)
}

fn doctor(world: &World, root: &Path, args: &[&str]) -> Value {
    world
        .person()
        .in_directory(root)
        .json(&[&["worktree", "doctor"], args].concat())
}

/// The findings, each as its word, Project, Worktree Id and suggested command.
fn findings(world: &World, root: &Path, args: &[&str]) -> Vec<[String; 4]> {
    let report = doctor(world, root, args);
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| {
            let text = |key: &str| finding[key].as_str().unwrap_or("-").to_owned();
            [
                text("word"),
                text("project"),
                text("worktree"),
                text("suggestion"),
            ]
        })
        .collect()
}

#[test]
fn a_healthy_workspace_reports_no_findings() {
    let world = World::new();
    let (root, _) = factory(&world);
    assert_eq!(
        doctor(&world, &root, &[]),
        json!({"workspace": "factory", "findings": []})
    );
    let shown = world
        .person()
        .in_directory(&root)
        .run(&["worktree", "doctor"])
        .ok();
    assert_eq!(shown, "Workspace factory: no drift found.\n");
}

/// Asserts the findings, as `--json` gives them and as people read them, each as its word,
/// Project, Worktree Id and suggested command, where `-` stands for none.
#[track_caller]
fn assert_findings(world: &World, root: &Path, args: &[&str], expected: &[[&str; 4]]) {
    let found = findings(world, root, args);
    let expected: Vec<[String; 4]> = expected
        .iter()
        .map(|finding| finding.map(str::to_owned))
        .collect();
    assert_eq!(found, expected);
    let shown = world
        .person()
        .in_directory(root)
        .run(&[&["worktree", "doctor"], args].concat())
        .ok();
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 2 * expected.len(), "{shown}");
    for (pair, [word, _, _, suggestion]) in lines.chunks(2).zip(&expected) {
        assert!(pair[0].starts_with(&format!("{word}: ")), "{shown}");
        assert_eq!(pair[1], format!("  run: {suggestion}"), "{shown}");
    }
}

/// Runs a suggested command as the Operator would, from the Workspace Root, and asserts that it
/// succeeds.
fn run_suggestion(world: &World, root: &Path, suggestion: &str) {
    let words: Vec<&str> = suggestion.split(' ').collect();
    match words.split_first() {
        Some((&"forge-workspaces", args)) => {
            world.person().in_directory(root).run(args).succeeded();
        }
        Some((&"git", args)) => {
            git(root, args);
        }
        // A shell command, run as printed.
        Some((&("printf" | "rm"), _)) => {
            let ran = std::process::Command::new("/bin/sh")
                .args(["-c", suggestion])
                .current_dir(root)
                .env_clear()
                .output()
                .unwrap();
            assert!(ran.status.success(), "{suggestion}: {ran:?}");
        }
        _ => panic!("no command: {suggestion}"),
    }
}

#[track_caller]
fn assert_healthy(world: &World, root: &Path) {
    assert_eq!(findings(world, root, &[]), Vec::<[String; 4]>::new());
}

fn worktree_path(root: &Path, slug: &str, id: &str) -> PathBuf {
    root.join(".forge-workspaces").join(slug).join(id)
}

#[test]
fn a_worktree_whose_setup_hook_has_not_succeeded_is_not_ready_until_create_runs_it() {
    let world = World::new();
    let (root, _) = factory(&world);
    let person = world.person().in_directory(&root);
    person
        .run(&["project", "edit", "forge", "--setup-hook", "true"])
        .ok();
    person
        .run(&[
            "worktree",
            "create",
            "forge",
            "t2",
            "--branch",
            "b2",
            "--base",
            "main",
            "--no-hook",
        ])
        .ok();
    let suggestion = "forge-workspaces worktree create factory/forge t2 --branch b2";
    assert_findings(
        &world,
        &root,
        &[],
        &[["worktree-not-ready", "factory/forge", "t2", suggestion]],
    );
    let report = doctor(&world, &root, &[]);
    let finding = &report["findings"][0];
    assert_eq!(finding["path"], arg(&worktree_path(&root, "forge", "t2")));
    assert!(
        finding["message"]
            .as_str()
            .unwrap()
            .contains("hook-pending"),
        "{finding}"
    );
    run_suggestion(&world, &root, suggestion);
    assert_healthy(&world, &root);
}

#[test]
fn a_worktree_whose_create_failed_is_not_ready_with_a_command_that_repairs_or_forgets_it() {
    let world = World::new();
    let wrapper = GitWrapper::install(&world, "worktree add");
    let mut world = world;
    world.stop();
    world.start_with_git(wrapper.path());
    let (root, _) = factory(&world);
    let person = world.person().in_directory(&root);
    let create = |id: &str, branch: &str| {
        person.run(&[
            "worktree", "create", "forge", id, "--branch", branch, "--base", "main",
        ])
    };
    // git failed before it made anything.
    wrapper.set(Fault::Fail);
    create("t2", "b2").refused(1, "git-failed");
    // git made it, then failed.
    wrapper.set(Fault::FailAfter);
    create("t3", "b3").refused(1, "git-failed");
    wrapper.set(Fault::None);
    let forget = "forge-workspaces worktree remove factory/forge t2";
    let repair = "forge-workspaces worktree create factory/forge t3 --branch b3";
    assert_findings(
        &world,
        &root,
        &[],
        &[
            ["worktree-not-ready", "factory/forge", "t2", forget],
            ["worktree-not-ready", "factory/forge", "t3", repair],
        ],
    );
    run_suggestion(&world, &root, forget);
    run_suggestion(&world, &root, repair);
    assert_healthy(&world, &root);
}

#[test]
fn a_missing_checkout_is_reported_with_the_remove_that_forgets_it() {
    let world = World::new();
    let (root, _) = factory(&world);
    std::fs::remove_dir_all(worktree_path(&root, "forge", "t1")).unwrap();
    let suggestion = "forge-workspaces worktree remove factory/forge t1";
    assert_findings(
        &world,
        &root,
        &[],
        &[["checkout-missing", "factory/forge", "t1", suggestion]],
    );
    run_suggestion(&world, &root, suggestion);
    assert_healthy(&world, &root);
}

#[test]
fn a_checkout_whose_git_link_broke_is_git_metadata_invalid_until_git_repairs_it() {
    let world = World::new();
    let (root, forge) = factory(&world);
    let path = worktree_path(&root, "forge", "t1");
    // As if the Repository had been somewhere else when the worktree was made.
    std::fs::write(
        path.join(".git"),
        "gitdir: /moved/forge/.git/worktrees/t1\n",
    )
    .unwrap();
    let suggestion = format!("git -C {} worktree repair {}", arg(&forge), arg(&path));
    assert_findings(
        &world,
        &root,
        &[],
        &[["git-metadata-invalid", "factory/forge", "t1", &suggestion]],
    );
    run_suggestion(&world, &root, &suggestion);
    assert_healthy(&world, &root);
}

#[test]
fn a_checkout_behind_a_symbolic_link_is_placement_invalid() {
    let world = World::new();
    let (root, _) = factory(&world);
    let path = worktree_path(&root, "forge", "t1");
    let elsewhere = world.root().join("elsewhere");
    std::fs::rename(&path, &elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &path).unwrap();
    let suggestion = "forge-workspaces worktree remove factory/forge t1 --force";
    assert_findings(
        &world,
        &root,
        &[],
        &[["placement-invalid", "factory/forge", "t1", suggestion]],
    );
    run_suggestion(&world, &root, suggestion);
    // Nothing on disk was touched.
    assert!(path.is_symlink());
    assert!(elsewhere.join(".git").is_file());
}

#[test]
fn unknown_directories_in_the_worktree_root_are_reported_with_recover_for_a_fixed_path() {
    let world = World::new();
    let (root, forge) = factory(&world);
    let by_hand = worktree_path(&root, "forge", "t9");
    git(
        &forge,
        &["worktree", "add", "-q", "-b", "b9", arg(&by_hand), "main"],
    );
    std::fs::create_dir_all(root.join(".forge-workspaces/stray/x")).unwrap();
    std::fs::create_dir(worktree_path(&root, "forge", ".notes")).unwrap();
    // Files are no directories, and the `.gitignore` is the Worktree Root's own.
    std::fs::write(root.join(".forge-workspaces/forge/README"), "x").unwrap();
    let recover = "forge-workspaces worktree recover factory/forge t9";
    assert_findings(
        &world,
        &root,
        &[],
        &[
            [
                "unknown-directory",
                "-",
                "-",
                "forge-workspaces project list --workspace factory",
            ],
            [
                "unknown-directory",
                "factory/forge",
                "-",
                "forge-workspaces worktree list --project factory/forge",
            ],
            ["unknown-directory", "factory/forge", "-", recover],
        ],
    );
    run_suggestion(&world, &root, recover);
    std::fs::remove_dir_all(root.join(".forge-workspaces/stray")).unwrap();
    std::fs::remove_dir(worktree_path(&root, "forge", ".notes")).unwrap();
    assert_healthy(&world, &root);
}

#[test]
fn a_missing_gitignore_is_reported_with_a_command_that_writes_it_again() {
    let world = World::new();
    let (root, _) = factory(&world);
    let gitignore = root.join(".forge-workspaces/.gitignore");
    std::fs::remove_file(&gitignore).unwrap();
    let suggestion = format!("printf '*\\n' > {}", arg(&gitignore));
    assert_findings(
        &world,
        &root,
        &[],
        &[["gitignore-missing", "-", "-", &suggestion]],
    );
    run_suggestion(&world, &root, &suggestion);
    assert_eq!(std::fs::read_to_string(&gitignore).unwrap(), "*\n");
    assert_healthy(&world, &root);
}

#[test]
fn an_altered_gitignore_is_reported_and_left_as_it_is() {
    let world = World::new();
    let (root, _) = factory(&world);
    let gitignore = root.join(".forge-workspaces/.gitignore");
    std::fs::write(&gitignore, "*\n!forge\n").unwrap();
    let suggestion = format!(
        "rm -f {path} && printf '*\\n' > {path}",
        path = arg(&gitignore)
    );
    assert_findings(
        &world,
        &root,
        &[],
        &[["gitignore-altered", "-", "-", &suggestion]],
    );
    assert_eq!(std::fs::read_to_string(&gitignore).unwrap(), "*\n!forge\n");
    run_suggestion(&world, &root, &suggestion);
    assert_eq!(std::fs::read_to_string(&gitignore).unwrap(), "*\n");
    assert_healthy(&world, &root);
    // A link there is replaced, and what it points at is left alone.
    let elsewhere = world.root().join("elsewhere");
    std::fs::write(&elsewhere, "mine\n").unwrap();
    std::fs::remove_file(&gitignore).unwrap();
    std::os::unix::fs::symlink(&elsewhere, &gitignore).unwrap();
    assert_findings(
        &world,
        &root,
        &[],
        &[["gitignore-altered", "-", "-", &suggestion]],
    );
    run_suggestion(&world, &root, &suggestion);
    assert_eq!(std::fs::read_to_string(&elsewhere).unwrap(), "mine\n");
    assert_eq!(std::fs::read_to_string(&gitignore).unwrap(), "*\n");
    assert_healthy(&world, &root);
}

#[test]
fn a_missing_repository_is_reported_once_for_its_project() {
    let world = World::new();
    let (root, forge) = factory(&world);
    let life = repository(&root.join("life"));
    world
        .person()
        .in_directory(&root)
        .run(&["project", "add", "life", "life"])
        .ok();
    std::fs::rename(life.join(".git"), root.join("life-git")).unwrap();
    std::fs::rename(forge.join(".git"), root.join("forge-git")).unwrap();
    let remove_life = "forge-workspaces project remove factory/life";
    assert_findings(
        &world,
        &root,
        &[],
        &[
            [
                "repository-missing",
                "factory/forge",
                "-",
                "forge-workspaces worktree list --project factory/forge",
            ],
            ["repository-missing", "factory/life", "-", remove_life],
        ],
    );
    run_suggestion(&world, &root, remove_life);
    std::fs::rename(root.join("forge-git"), forge.join(".git")).unwrap();
    assert_healthy(&world, &root);
}

#[test]
fn git_worktrees_in_the_worktree_root_unknown_to_the_store_are_reported() {
    let world = World::new();
    let (root, forge) = factory(&world);
    let gone = worktree_path(&root, "forge", "t8");
    let locked = worktree_path(&root, "forge", "t9");
    for (path, branch) in [(&gone, "b8"), (&locked, "b9")] {
        git(
            &forge,
            &["worktree", "add", "-q", "-b", branch, arg(path), "main"],
        );
    }
    git(&forge, &["worktree", "lock", arg(&locked)]);
    std::fs::remove_dir_all(&gone).unwrap();
    std::fs::remove_dir_all(&locked).unwrap();
    // Outside the Worktree Root, git's worktrees are none of doctor's business.
    git(
        &forge,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "b7",
            arg(&world.root().join("outside")),
            "main",
        ],
    );
    let drop = format!(
        "git -C {} worktree remove --force {}",
        arg(&forge),
        arg(&gone)
    );
    let unlock = format!("git -C {} worktree unlock {}", arg(&forge), arg(&locked));
    assert_findings(
        &world,
        &root,
        &[],
        &[
            ["unknown-git-worktree", "factory/forge", "-", &drop],
            ["unknown-git-worktree", "factory/forge", "-", &unlock],
        ],
    );
    run_suggestion(&world, &root, &drop);
    run_suggestion(&world, &root, &unlock);
    assert_findings(
        &world,
        &root,
        &[],
        &[[
            "unknown-git-worktree",
            "factory/forge",
            "-",
            &format!(
                "git -C {} worktree remove --force {}",
                arg(&forge),
                arg(&locked)
            ),
        ]],
    );
}

/// Drift of every kind in the Projects `forge` and `life`.
fn drifted(world: &World) -> PathBuf {
    let (root, _) = factory(world);
    let person = world.person().in_directory(&root);
    let life = repository(&root.join("life"));
    person.run(&["project", "add", "life", "life"]).ok();
    person
        .run(&[
            "worktree", "create", "life", "l1", "--branch", "l1", "--base", "main",
        ])
        .ok();
    std::fs::remove_dir_all(worktree_path(&root, "life", "l1")).unwrap();
    std::fs::create_dir(worktree_path(&root, "forge", "stray")).unwrap();
    std::fs::create_dir(worktree_path(&root, "life", "stray")).unwrap();
    std::fs::create_dir(root.join(".forge-workspaces/old")).unwrap();
    std::fs::remove_file(root.join(".forge-workspaces/.gitignore")).unwrap();
    git(
        &life,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "l9",
            arg(&worktree_path(&root, "forge", "l9")),
            "main",
        ],
    );
    std::fs::write(worktree_path(&root, "forge", "t1").join(".git"), "x").unwrap();
    root
}

#[test]
fn project_limits_the_findings_to_that_project() {
    let world = World::new();
    let root = drifted(&world);
    let words = |args: &[&str]| -> Vec<(String, String)> {
        findings(&world, &root, args)
            .into_iter()
            .map(|[word, project, ..]| (word, project))
            .collect()
    };
    let pair = |word: &str, project: &str| (word.to_owned(), project.to_owned());
    assert_eq!(
        words(&[]),
        [
            pair("gitignore-missing", "-"),
            pair("unknown-directory", "-"),
            pair("git-metadata-invalid", "factory/forge"),
            // The worktree of `life` that git has in `forge`'s Slug folder.
            pair("unknown-directory", "factory/forge"),
            pair("unknown-directory", "factory/forge"),
            pair("checkout-missing", "factory/life"),
            pair("unknown-directory", "factory/life"),
            pair("unknown-git-worktree", "factory/life"),
        ]
    );
    assert_eq!(
        words(&["--project", "life"]),
        [
            pair("checkout-missing", "factory/life"),
            pair("unknown-directory", "factory/life"),
            pair("unknown-git-worktree", "factory/life"),
        ]
    );
    // From outside every root, by its Project Reference.
    let outside = world
        .person()
        .json(&["worktree", "doctor", "--project", "factory/forge"]);
    let words: Vec<&str> = outside["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| finding["word"].as_str().unwrap())
        .collect();
    assert_eq!(
        words,
        [
            "git-metadata-invalid",
            "unknown-directory",
            "unknown-directory"
        ]
    );
}

/// Every file, directory and link under a directory, with what it holds and when it changed.
fn snapshot(directory: &Path) -> BTreeMap<PathBuf, (String, Vec<u8>, i64, i64)> {
    let mut found = BTreeMap::new();
    let mut pending = vec![directory.to_owned()];
    while let Some(path) = pending.pop() {
        let metadata = std::fs::symlink_metadata(&path).unwrap();
        let held = if metadata.is_symlink() {
            std::fs::read_link(&path)
                .unwrap()
                .into_os_string()
                .into_encoded_bytes()
        } else if metadata.is_dir() {
            let mut names = Vec::new();
            for entry in std::fs::read_dir(&path).unwrap() {
                let entry = entry.unwrap().path();
                names.extend_from_slice(entry.as_os_str().as_encoded_bytes());
                pending.push(entry);
            }
            names
        } else {
            std::fs::read(&path).unwrap()
        };
        let kind = format!("{:?}", metadata.file_type());
        found.insert(path, (kind, held, metadata.mtime(), metadata.mtime_nsec()));
    }
    found
}

#[test]
fn doctor_changes_no_file_directory_git_state_or_store_state() {
    let world = World::new();
    let root = drifted(&world);
    // A checkout whose index is out of date, which `git status` would refresh.
    let life = root.join("life");
    std::fs::write(life.join("tracked.txt"), "one").unwrap();
    git(&life, &["add", "tracked.txt"]);
    git(&life, &["commit", "-q", "-m", "tracked"]);
    let person = world.person().in_directory(&root);
    person
        .run(&[
            "worktree", "create", "life", "l2", "--branch", "l2", "--base", "main",
        ])
        .ok();
    let stored = || {
        [
            person.json(&["workspace", "list"]),
            person.json(&["project", "list"]),
            person.json(&["worktree", "list"]),
        ]
    };
    let rows = stored();
    // The same content written again leaves the index's stat data out of date.
    std::fs::write(
        worktree_path(&root, "life", "l2").join("tracked.txt"),
        "one",
    )
    .unwrap();
    let files = snapshot(&world.root().join("roots"));
    let report = doctor(&world, &root, &[]);
    assert!(!report["findings"].as_array().unwrap().is_empty());
    person.run(&["worktree", "doctor"]).ok();
    doctor(&world, &root, &["--project", "life"]);
    let after = snapshot(&world.root().join("roots"));
    let changed: Vec<&PathBuf> = files
        .keys()
        .chain(after.keys())
        .filter(|path| files.get(*path) != after.get(*path))
        .collect();
    assert!(changed.is_empty(), "{changed:?}");
    // The index was out of date, as `list`, which reads git's status, shows by refreshing it.
    stored();
    assert_ne!(snapshot(&world.root().join("roots")), files);
    assert_eq!(stored(), rows);
}
