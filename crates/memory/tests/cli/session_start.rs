//! The session-start hook script of the `forge-memory` skill, with the real `forge-memory` and a
//! stand-in `forge-workspaces`, whose answers are written as the real one prints them.
use crate::{
    memories::world_at,
    support::{Caller, Ran, StandIn, TestClock, World, system_program},
};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::fs::{PermissionsExt, symlink},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const SCRIPT: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../skills/forge-memory/session-start.py"
);
const HERE: &str = "here --json";
const PROJECTS: &str = "project list --json";

const PROJECT_IDS: [&str; 4] = ["factory-workspace", "forge", "life-engine", "pixelgen"];

/// A World with the script installed alone, `forge-memory` on `PATH`, and one Memory for
/// everywhere and one for each of four Projects.
fn session() -> (World, Caller) {
    let (world, person) = world_at(&TestClock::new(), &PROJECT_IDS);
    for project in PROJECT_IDS {
        let summary = format!("about {project}");
        person
            .run(&["add", "--summary", &summary, "--project", project])
            .ok();
    }
    person
        .run(&["add", "--summary", "café", "--no-projects"])
        .ok();
    symlink(
        env!("CARGO_BIN_EXE_forge-memory"),
        world.bin().join("forge-memory"),
    )
    .unwrap();
    fs::create_dir(world.root().join("installed")).unwrap();
    fs::copy(SCRIPT, world.root().join("installed/session-start.py")).unwrap();
    (world, person)
}

/// The script, ready to run in the Caller's folder, which is not the script's.
fn script(world: &World, person: &Caller, projects: &[&str]) -> Command {
    let mut command = person.program(&system_program("python3"));
    command
        .arg(world.root().join("installed/session-start.py"))
        .args(projects);
    command
}

fn start(world: &World, person: &Caller, projects: &[&str]) -> Ran {
    Ran::from(script(world, person, projects).output().unwrap())
}

/// What `forge-memory index` prints for these Projects.
#[track_caller]
fn index(person: &Caller, projects: &[&str]) -> String {
    let mut args = vec!["index"];
    for project in projects {
        args.extend(["--project", project]);
    }
    person.run(&args).ok()
}

/// The `workspace` part of every `here` answer, which names this Source Repository.
fn workspace_with(source_repository: &Value) -> Value {
    json!({
        "id": "factory",
        "root": "/home/me/work/factory",
        "source_repository": source_repository,
    })
}

fn workspace() -> Value {
    workspace_with(&json!({
        "id": "factory-workspace",
        "repository": "workspace",
        "repository_path": "/home/me/work/factory/workspace",
    }))
}

/// `here` at the Workspace Root, outside every Repository.
fn at_root(workspace: &Value) -> String {
    format!("{}\n", json!({"workspace": workspace}))
}

/// `project list --json` in the Workspace, with these Projects linked.
fn linked(ids: &[&str]) -> String {
    let projects: Vec<Value> = ids
        .iter()
        .map(|id| {
            json!({
                "id": id,
                "workspace": "factory",
                "repository": id,
                "repository_path": format!("/home/me/work/factory/{id}"),
                "setup_hook": null,
                "facts": [],
            })
        })
        .collect();
    format!(
        "{}\n",
        json!({"workspace": "factory", "projects": projects})
    )
}

/// The Index for these Projects, then the line that names the others.
fn with_others(person: &Caller, projects: &[&str], others: &str) -> String {
    let index = index(person, projects);
    format!(
        "{index}\nLoad another Project's Memories when you work on it: \
         forge-memory index --project <id> ({others})\n"
    )
}

/// `here` in this Project's Repository.
fn in_project(id: &str) -> Value {
    let path = format!("/home/me/work/factory/{id}");
    json!({
        "workspace": workspace(),
        "project": {"id": id, "repository": id, "repository_path": path},
    })
}

/// Makes the stand-in fail this command as forge-workspaces does with `--json`.
fn fail(stand_in: &StandIn, command: &str, code: u8, word: &str, message: &str, hint: &str) {
    let error = json!({"error": {"word": word, "message": message}});
    let said = format!("forge-workspaces: {word}: {message}{hint}\n");
    stand_in.answer(command, code, &format!("{error}\n"), &said);
}

#[test]
fn inside_a_repository_or_its_managed_worktree_it_loads_that_project() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    let mut in_worktree = in_project("forge");
    in_worktree["worktree"] = json!({
        "id": "t1",
        "path": "/home/me/work/factory/.forge-workspaces/forge/t1",
        "state": "ready",
        "branch": "t1",
    });
    let expected = index(&person, &["forge"]);
    assert!(expected.contains("about forge") && expected.contains("café"));
    for here in [in_project("forge"), in_worktree] {
        workspaces.answer(HERE, 0, &format!("{here}\n"), "");
        assert_eq!(start(&world, &person, &[]).ok(), expected);
    }
    assert_eq!(workspaces.calls(), [HERE, HERE]);
    // It asks about the folder the session starts in.
    assert_eq!(workspaces.directory(), world.root().join("work"));
}

#[test]
fn at_the_root_it_loads_the_source_repositorys_project_and_names_the_others() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    workspaces.answer(HERE, 0, &at_root(&workspace()), "");
    workspaces.answer(
        PROJECTS,
        0,
        &linked(&["factory-workspace", "forge", "pixelgen"]),
        "",
    );
    let shown = start(&world, &person, &[]).ok();
    assert_eq!(
        shown,
        with_others(&person, &["factory-workspace"], "forge, pixelgen")
    );
    assert!(shown.contains("about factory-workspace") && !shown.contains("about forge"));
    assert_eq!(workspaces.calls(), [HERE, PROJECTS]);
    assert_eq!(workspaces.directory(), world.root().join("work"));
}

#[test]
fn at_the_root_of_a_workspace_without_a_source_repository_it_loads_only_what_applies_everywhere() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    workspaces.answer(HERE, 0, &at_root(&workspace_with(&Value::Null)), "");
    workspaces.answer(PROJECTS, 0, &linked(&["forge", "pixelgen"]), "");
    assert_eq!(
        start(&world, &person, &[]).ok(),
        with_others(&person, &[], "forge, pixelgen")
    );
}

#[test]
fn at_the_root_with_a_forge_workspaces_that_names_no_source_repository_it_asks_for_an_upgrade() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    // As forge-workspaces printed it before it named the Source Repository.
    let older = json!({"id": "factory", "root": "/home/me/work/factory"});
    workspaces.answer(HERE, 0, &at_root(&older), "");
    workspaces.answer(PROJECTS, 0, &linked(&["forge", "pixelgen"]), "");
    let upgrade = "Only Memories that apply everywhere are loaded: forge-workspaces doesn't name \
                   the Source Repository; upgrade it\n\n";
    assert_eq!(
        start(&world, &person, &[]).ok(),
        format!("{upgrade}{}", with_others(&person, &[], "forge, pixelgen"))
    );
}

#[test]
fn at_the_root_without_other_projects_or_their_list_it_adds_no_line() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    workspaces.answer(HERE, 0, &at_root(&workspace()), "");
    let source_only = index(&person, &["factory-workspace"]);
    for listed in [linked(&["factory-workspace"]), linked(&[])] {
        workspaces.answer(PROJECTS, 0, &listed, "");
        assert_eq!(start(&world, &person, &[]).ok(), source_only);
    }
    // A list that can't be read adds no notice either.
    fail(
        &workspaces,
        PROJECTS,
        6,
        "daemon-unavailable",
        "it stopped.",
        "",
    );
    assert_eq!(start(&world, &person, &[]).ok(), source_only);
    for answer in ["", "[]", r#"{"projects": [{"name": "forge"}]}"#] {
        workspaces.answer(PROJECTS, 0, answer, "");
        assert_eq!(start(&world, &person, &[]).ok(), source_only);
    }
}

#[test]
fn projects_given_as_arguments_are_loaded_without_asking_forge_workspaces() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    assert_eq!(
        start(&world, &person, &["pixelgen", "forge"]).ok(),
        index(&person, &["pixelgen", "forge"])
    );
    assert!(workspaces.calls().is_empty());
}

#[test]
fn outside_every_workspace_it_loads_only_what_applies_everywhere() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    fail(
        &workspaces,
        HERE,
        1,
        "not-in-workspace",
        "/tmp is inside no Workspace Root.",
        "\nhint: forge-workspaces workspace list",
    );
    assert_eq!(start(&world, &person, &[]).ok(), index(&person, &[]));
    assert_eq!(workspaces.calls(), [HERE]);
}

#[test]
fn without_forge_workspaces_it_loads_only_what_applies_everywhere_and_says_nothing() {
    let (world, person) = session();
    assert_eq!(start(&world, &person, &[]).ok(), index(&person, &[]));
}

/// The Memories that apply everywhere, after one line that says why there are no others.
fn only_everywhere(person: &Caller, why: &str) -> String {
    let everywhere = index(person, &[]);
    format!("Only Memories that apply everywhere are loaded: {why}\n\n{everywhere}")
}

#[test]
fn when_forge_workspaces_fails_it_says_why_before_what_applies_everywhere() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    let unavailable = "no socket: there is no ~/daemon/workspaces.sock, so no daemon runs there. \
                       Ask the Operator to run forgeup start workspaces.";
    let expected = only_everywhere(
        &person,
        &format!("forge-workspaces: daemon-unavailable: {unavailable}"),
    );
    fail(&workspaces, HERE, 6, "daemon-unavailable", unavailable, "");
    assert_eq!(start(&world, &person, &[]).ok(), expected);

    fail(
        &workspaces,
        HERE,
        6,
        "daemon-unavailable",
        unavailable,
        "\nhint: nothing that fits one line",
    );
    assert_eq!(start(&world, &person, &[]).ok(), expected);

    // It ends without a word, or with an answer of another shape.
    workspaces.answer(HERE, 7, "", "");
    assert_eq!(
        start(&world, &person, &[]).ok(),
        only_everywhere(&person, "forge-workspaces: failed with exit code 7")
    );
    let strange_source = at_root(&workspace_with(&json!("factory-workspace")));
    for answer in [
        "",
        "no JSON",
        "[]",
        r#"{"project": "factory/forge"}"#,
        &strange_source,
        // A `workspace` that is no object says nothing of the Source Repository.
        r#"{"workspace": "factory"}"#,
        r#"{"workspace": ["source_repository"]}"#,
    ] {
        workspaces.answer(HERE, 0, answer, "");
        assert_eq!(
            start(&world, &person, &[]).ok(),
            only_everywhere(&person, "forge-workspaces: gave an answer of unknown shape")
        );
    }
}

#[test]
fn when_forge_memory_fails_or_is_missing_it_prints_one_line_and_nothing_else() {
    let (mut world, person) = session();
    let nothing = "No Memories are loaded: forge-memory:";
    assert!(
        start(&world, &person, &["a.b"])
            .ok()
            .starts_with(&format!("{nothing} invalid-id: \"a.b\" is no Project Id"))
    );

    world.stop();
    let stopped = format!(
        "{nothing} daemon-unavailable: no socket: there is no ~/daemon/memory.sock, so no daemon \
         runs there. Ask the Operator to run forgeup start memory.\n"
    );
    assert_eq!(start(&world, &person, &["forge"]).ok(), stopped);
    // Also when forge-workspaces fails before it.
    let workspaces = StandIn::install(&world, "forge-workspaces");
    fail(&workspaces, HERE, 6, "storage-error", "it broke.", "");
    assert_eq!(start(&world, &person, &[]).ok(), stopped);

    fs::remove_file(world.bin().join("forge-memory")).unwrap();
    let missing = format!("{nothing} not installed, or not on PATH\n");
    assert_eq!(start(&world, &person, &[]).ok(), missing);
}

#[test]
fn a_program_that_cannot_be_run_is_a_failure() {
    let (world, person) = session();
    let program = world.bin().join("forge-workspaces");
    fs::write(&program, "no program").unwrap();
    fs::set_permissions(&program, fs::Permissions::from_mode(0o755)).unwrap();
    let shown = start(&world, &person, &[]).ok();
    let (why, rest) = shown.split_once("\n\n").unwrap();
    assert!(
        why.starts_with("Only Memories that apply everywhere are loaded: forge-workspaces: "),
        "{shown}"
    );
    assert_eq!(rest, index(&person, &[]));
}

#[test]
fn standard_input_is_ignored() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    workspaces.answer(HERE, 0, &in_project("forge").to_string(), "");
    let mut child = script(&world, &person, &[])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // An agent's hook input, from which nothing is taken. The pipe stays open.
    let mut input = child.stdin.take().unwrap();
    input.write_all(br#"{"cwd": "/elsewhere"}"#).unwrap();
    let ran = Ran::from(child.wait_with_output().unwrap());
    drop(input);
    assert_eq!(ran.ok(), index(&person, &["forge"]));
    assert_eq!(workspaces.directory(), world.root().join("work"));
}

/// A session that stops reading, or whose output has nowhere to go, gets no error either.
#[test]
fn output_that_cannot_be_written_is_no_failure() {
    let (world, person) = session();
    // Closed by its reader, full, and closed from the start.
    let (reader, unread) = std::io::pipe().unwrap();
    drop(reader);
    let full = fs::File::options().write(true).open("/dev/full").unwrap();
    for output in [Stdio::from(unread), Stdio::from(full)] {
        let ran = script(&world, &person, &[]).stdout(output).output();
        Ran::from(ran.unwrap()).ok();
    }
    let mut closed = person.program(&system_program("sh"));
    closed
        .args(["-c", r#"exec "$@" >&-"#, "sh"])
        .arg(system_program("python3"))
        .arg(world.root().join("installed/session-start.py"));
    Ran::from(closed.output().unwrap()).ok();
}

/// Runs the script while a program hangs, and returns what it printed after its 10 seconds.
#[track_caller]
fn given_up(world: &World, person: &Caller) -> String {
    let started = Instant::now();
    let shown = start(world, person, &[]).ok();
    let took = started.elapsed();
    assert!(
        (Duration::from_secs(10)..Duration::from_secs(20)).contains(&took),
        "{took:?}"
    );
    shown
}

#[test]
fn a_forge_workspaces_that_hangs_is_given_up_on() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    let hanging = workspaces.hang(HERE);
    assert_eq!(
        given_up(&world, &person),
        only_everywhere(&person, "forge-workspaces: no answer within 10 seconds")
    );
    hanging.assert_gone();
}

#[test]
fn a_project_list_that_hangs_is_given_up_on_without_a_line() {
    let (world, person) = session();
    let workspaces = StandIn::install(&world, "forge-workspaces");
    workspaces.answer(HERE, 0, &at_root(&workspace()), "");
    let hanging = workspaces.hang(PROJECTS);
    assert_eq!(
        given_up(&world, &person),
        index(&person, &["factory-workspace"])
    );
    hanging.assert_gone();
}

#[test]
fn a_forge_memory_that_hangs_is_given_up_on() {
    let (world, person) = session();
    fs::remove_file(world.bin().join("forge-memory")).unwrap();
    let hanging = StandIn::install(&world, "forge-memory").hang("index");
    assert_eq!(
        given_up(&world, &person),
        "No Memories are loaded: forge-memory: no answer within 10 seconds\n"
    );
    hanging.assert_gone();
}
