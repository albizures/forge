//! Bringing up a Roster: one Start per entry whose Label is not Running.
use crate::support::{Shell, World};
use serde_json::Value;

/// Writes a Roster beside the Callers' working directory and returns its name there.
fn roster(world: &World, text: &str) -> &'static str {
    std::fs::write(world.work().join("team.toml"), text).unwrap();
    "team.toml"
}

const TEAM: &str = r#"
[[agent]]
label = "lint"
kind = "claude"
terminal = "headless"
prompt = "Lint it."

[[agent]]
label = "docs"
kind = "pi"
terminal = "headless"
"#;

#[test]
fn up_starts_each_entry_and_prints_one_line_for_each() {
    let world = World::new();
    let team = roster(&world, TEAM);
    let out = world.person().run(&["up", team]).ok();
    assert_eq!(out, "lint  s1  started\ndocs  s2  started\n");
    let lint = world.record("s1");
    assert_eq!(lint.kind, "claude");
    assert_eq!(lint.args.last().unwrap(), "Lint it.");
    assert_eq!(world.record("s2").kind, "pi");
}

#[track_caller]
fn refused_before_anything_starts(world: &World, text: &str) -> String {
    let team = roster(world, text);
    let message = world
        .person()
        .run(&["up", team])
        .refused(1, "roster-invalid");
    assert_eq!(
        world.person().json(&["agents", "--all"]),
        serde_json::json!({"agents": []})
    );
    message
}

#[test]
fn a_roster_with_a_mistake_in_any_entry_starts_nothing() {
    let world = World::new();
    let path = world.work().join("team.toml");
    let path = path.to_str().unwrap();
    let message = refused_before_anything_starts(&world, &format!("{TEAM}{TEAM}"));
    assert_eq!(
        message,
        format!("the Roster {path} has the Label lint twice; each entry's Label is its own.\n")
    );
    let message = refused_before_anything_starts(
        &world,
        &format!("{TEAM}\n[[agent]]\nlabel = \"x\"\nkind = \"pi\"\ncolour = \"red\"\n"),
    );
    assert_eq!(
        message,
        format!(
            "the Roster {path} entry 3: has the unknown key colour; the keys are label, kind, \
             terminal, isolation, folder, flags, account, prompt and prompt_file.\n"
        )
    );
    let message = refused_before_anything_starts(
        &world,
        &format!(
            "{TEAM}\n[[agent]]\nlabel = \"x\"\nkind = \"pi\"\nprompt = \"a\"\nprompt_file = \"b\"\n"
        ),
    );
    assert_eq!(
        message,
        format!("the Roster {path} entry 3: has both prompt and prompt_file; give one at most.\n")
    );
    let message = refused_before_anything_starts(&world, &format!("team = 1\n{TEAM}"));
    assert!(message.contains("unknown key team"), "{message}");
    let message = refused_before_anything_starts(
        &world,
        &format!("{TEAM}\n[[agent]]\nlabel = \"x\"\nkind = \"pi\"\nflags = [\"-p\"]\n"),
    );
    assert!(
        message.starts_with(&format!("the Roster {path} entry 3: ")),
        "{message}"
    );
    let message =
        refused_before_anything_starts(&world, "[[agent]]\nlabel = \"S1\"\nkind = \"pi\"\n");
    assert!(message.contains("no Label"), "{message}");
    let message = refused_before_anything_starts(&world, "[[agent]]\nlabel = \"a\"\n");
    assert!(message.ends_with("entry 1: has no kind.\n"), "{message}");
}

#[test]
fn up_twice_starts_nothing_the_second_time_and_reports_each_skip() {
    let world = World::new();
    let team = roster(&world, TEAM);
    world.person().run(&["up", team]).ok();
    let again = world.person().run(&["up", team]).ok();
    assert_eq!(
        again,
        "lint  skipped: s1 is Running  started\ndocs  skipped: s2 is Running  started\n"
    );
    let all: Value = world.person().json(&["agents", "--all"]);
    assert_eq!(all["agents"].as_array().unwrap().len(), 2);
}

fn principal(world: &World, start: &str) -> String {
    let shown: Value = world.person().json(&["show", start]);
    shown["start"]["principal"].as_str().unwrap().to_owned()
}

#[test]
fn an_entry_that_ended_comes_back_as_the_same_principal_unless_fresh() {
    let world = World::new();
    let team = roster(&world, TEAM);
    world.person().run(&["up", team]).ok();
    world.record("s1").end();
    let again = world.person().run(&["up", team]).ok();
    assert_eq!(
        again,
        "lint  s3  started\ndocs  skipped: s2 is Running  started\n"
    );
    assert_eq!(principal(&world, "s3"), principal(&world, "s1"));
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "ended");

    world.record("s3").end();
    world.person().run(&["up", team, "--fresh"]).ok();
    let fourth = principal(&world, "s4");
    assert_ne!(fourth, principal(&world, "s1"));
    assert_ne!(fourth, principal(&world, "s2"));
}

#[test]
fn only_limits_up_to_the_named_entries() {
    let world = World::new();
    let team = roster(
        &world,
        &format!("{TEAM}\n[[agent]]\nlabel = \"test\"\nkind = \"pi\"\nterminal = \"headless\"\n"),
    );
    let out = world
        .person()
        .run(&["up", team, "--only", "test", "--only", "lint"])
        .ok();
    assert_eq!(out, "lint  s1  started\ntest  s2  started\n");
    assert_eq!(world.record("s2").kind, "pi");
    let message = world
        .person()
        .run(&["up", team, "--only", "nobody"])
        .refused(1, "refused");
    assert_eq!(message, "the Roster has no entry with the Label nobody.\n");
}

#[test]
fn paths_are_relative_to_the_roster_and_folder_defaults_to_its_own() {
    let world = World::new();
    let team = world.root().join("team");
    std::fs::create_dir_all(team.join("app")).unwrap();
    std::fs::write(team.join("brief.md"), "Line one.\nLine two.\n").unwrap();
    std::fs::write(
        team.join("team.toml"),
        "[[agent]]\nlabel = \"app\"\nkind = \"claude\"\nterminal = \"headless\"\nfolder = \"app\"\n\
         prompt_file = \"brief.md\"\n\n[[agent]]\nlabel = \"home\"\nkind = \"pi\"\n\
         terminal = \"headless\"\naccount = \"pi-account\"\n",
    )
    .unwrap();
    world
        .person()
        .run(&["up", "../team/team.toml", "--skip-trust-check"])
        .ok();
    let app = world.record("s1");
    assert_eq!(app.cwd, team.join("app"));
    assert_eq!(app.args.last().unwrap(), "Line one.\nLine two.\n");
    let home = world.record("s2");
    assert_eq!(home.cwd, team);
    assert_eq!(
        home.env["PI_CODING_AGENT_DIR"],
        team.join("pi-account").to_str().unwrap()
    );
}

#[test]
fn up_carries_on_past_a_failed_entry_and_then_fails() {
    let world = World::new();
    let team = roster(
        &world,
        "[[agent]]\nlabel = \"gone\"\nkind = \"pi\"\nterminal = \"headless\"\nfolder = \"nowhere\"\n\
         \n[[agent]]\nlabel = \"lint\"\nkind = \"claude\"\nterminal = \"headless\"\n",
    );
    let ran = world.person().run(&["up", team]);
    assert_eq!(ran.code, 1, "{ran:?}");
    assert!(
        ran.stdout
            .starts_with("gone  not started  failed: folder-missing: the working folder "),
        "{ran:?}"
    );
    assert!(ran.stdout.ends_with("\nlint  s1  started\n"), "{ran:?}");
    assert_eq!(
        ran.stderr,
        "forge-crew: failed: 1 of 2 Roster entries failed; the others were brought up.\n\
         hint: forge-crew agents --all\n"
    );

    let ran = world.person().run(&["up", team, "--json"]);
    assert_eq!(ran.code, 1, "{ran:?}");
    let mut lines = ran.stdout.lines();
    let brought: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(brought["entries"][0]["label"], "gone");
    assert_eq!(brought["entries"][0]["state"], "failed");
    assert_eq!(brought["entries"][0]["start"], Value::Null);
    assert_eq!(brought["entries"][1]["skipped"], "s1 is Running");
    assert_eq!(brought["entries"][1]["start"], "s1");
    let error: Value = serde_json::from_str(lines.next().unwrap()).unwrap();
    assert_eq!(error["error"]["word"], "failed");
}

#[test]
fn a_start_that_fails_after_its_reservation_is_reported_with_its_id() {
    let world = World::new();
    let team = roster(
        &world,
        "[[agent]]\nlabel = \"crash\"\nkind = \"pi\"\nterminal = \"headless\"\n",
    );
    let ran = world
        .person()
        .env("FAKE_KIND_CUE", "exit:3")
        .run(&["up", team]);
    assert_eq!(ran.code, 1, "{ran:?}");
    assert!(ran.stdout.starts_with("crash  s1  failed: "), "{ran:?}");
}

#[test]
fn an_entry_without_a_terminal_opens_a_herdr_tab_and_skips_once_herdr_shows_it() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let _herdr = world.herdr(&shell);
    let team = roster(&world, "[[agent]]\nlabel = \"fixer\"\nkind = \"claude\"\n");
    let out = world.in_herdr().run(&["up", team]).ok();
    assert_eq!(out, "fixer  s1  started\n");
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["terminal"], "herdr");
    let again = world.in_herdr().run(&["up", team]).ok();
    assert_eq!(again, "fixer  skipped: s1 is Running  started\n");
}

#[test]
fn an_entry_in_a_workshop_is_started_there_after_the_same_checks() {
    let world = World::new();
    let workshop = world.workshop();
    let team = roster(
        &world,
        r#"
[[agent]]
label = "inside"
kind = "claude"
terminal = "headless"
isolation = "workshop:dev"
prompt = "Work inside."

[[agent]]
label = "stopped"
kind = "pi"
terminal = "headless"
isolation = "workshop:dev"
"#,
    );
    let out = world.person().run(&["up", team, "--only", "inside"]).ok();
    assert_eq!(out, "inside  s1  started\n");
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["workshop"], "dev");
    assert_eq!(
        shown["start"]["place"]["workshop_group"],
        world.record("s1").pid
    );

    workshop.status("Stopped");
    let ran = world.person().run(&["up", team]);
    assert_eq!(ran.code, 1, "{ran:?}");
    assert!(
        ran.stdout.starts_with(
            "inside  skipped: s1 is Running  started\nstopped  not started  failed: \
             workshop-refused: workshop dev \
             is Stopped, not Ready."
        ),
        "{ran:?}"
    );
    let isolation = "[[agent]]\nlabel = \"x\"\nkind = \"pi\"\nisolation = \"workshop:a/b\"\n";
    let message = refused_before_anything_starts(&World::new(), isolation);
    assert!(
        message.contains("isolation is workshop:a/b; a/b is no workshop name"),
        "{message}"
    );
}
