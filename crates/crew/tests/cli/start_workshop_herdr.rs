//! `start --isolation workshop:<name>` in a herdr tab: the CLI also checks that a tunnel to the
//! chosen herdr is connected, the launcher stays in the pane as the Kind's foreground process and
//! runs `workshop exec` with herdr's variables passed by name, and the Agent is observed and
//! stopped through herdr, as a host one is.
use crate::support::{FakeHerdr, FakeWorkshop, PANE, Shell, TAB, World, arg};
use forge_identity::{PublicKey, check};
use serde_json::Value;
use std::{fs, path::PathBuf, time::SystemTime};

/// A World with its herdr, and a Ready workshop whose definition gives a system slot the herdr's
/// socket, connected.
fn world() -> (World, FakeWorkshop, FakeHerdr, Shell) {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr(&shell);
    let workshop = world.workshop();
    // HOME is the World's root, which holds the herdr socket.
    workshop.define(&[("herdr", "$HOME/herdr.sock")]);
    workshop.connect(&["herdr"]);
    (world, workshop, herdr, shell)
}

fn start<'a>(label: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    [
        &[
            "start",
            "claude",
            "--label",
            label,
            "--isolation",
            "workshop:dev",
        ][..],
        extra,
    ]
    .concat()
}

fn public_key(world: &World) -> PublicKey {
    let shown = world.person().run(&["identity", "key"]).ok();
    shown.lines().next().unwrap().parse().unwrap()
}

/// A process's parent, and the program it runs.
fn parent(pid: i32) -> (i32, PathBuf) {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat")).unwrap();
    let (_, rest) = stat.rsplit_once(')').unwrap();
    let parent: i32 = rest.split_whitespace().nth(1).unwrap().parse().unwrap();
    let program = fs::read_link(format!("/proc/{parent}/exe")).unwrap();
    (parent, program)
}

/// The name a process was run by.
fn name(pid: i32) -> String {
    fs::read_to_string(format!("/proc/{pid}/comm"))
        .unwrap()
        .trim_end()
        .to_owned()
}

#[test]
fn the_kind_runs_inside_under_a_launcher_named_after_it_with_herdrs_variables_by_name() {
    let (world, workshop, herdr, _shell) = world();
    let shown = world
        .in_herdr()
        .run(&start(
            "fixer",
            &["--prompt", "Fix it.", "--", "--model", "sonnet"],
        ))
        .ok();
    assert_eq!(
        shown,
        format!("s1 started in a herdr tab in workshop dev, pane {PANE}\n")
    );

    let record = world.record("s1");
    // Interactive: the prompt is the first message.
    assert_eq!(record.args, ["--model", "sonnet", "Fix it."]);
    assert_eq!(record.cwd, world.work());
    let token = &record.env["FORGE_IDENTITY"];
    let checked = check(token, &[public_key(&world)], SystemTime::now()).unwrap();
    assert_eq!(checked.start.as_deref(), Some("s1"));
    assert_eq!(record.env["FORGE_CREW_START"], "s1");
    assert_eq!(record.env["HERDR_ENV"], "1");
    assert_eq!(record.env["HERDR_SOCKET_PATH"], arg(&world.herdr_socket()));
    assert_eq!(record.env["HERDR_PANE_ID"], PANE);

    // The launcher was not replaced: it is still the parent of `workshop exec`, which runs the
    // Kind, and herdr sees it by its name.
    let (exec, _) = parent(record.pid);
    assert_eq!(name(exec), "workshop");
    let (launcher, program) = parent(exec);
    assert_eq!(name(launcher), "claude");
    assert_eq!(
        program,
        PathBuf::from(env!("CARGO_BIN_EXE_forge-crew"))
            .canonicalize()
            .unwrap()
    );

    let calls = workshop.calls();
    let exec = calls
        .iter()
        .find(|call| call.contains(&"--model".to_owned()))
        .expect("the launch's workshop exec");
    let root = world.root();
    let work = world.work();
    assert_eq!(exec[..5], ["exec", "-p", arg(&root), "-w", arg(&work)]);
    for name in [
        "HERDR_ENV",
        "HERDR_SOCKET_PATH",
        "HERDR_PANE_ID",
        "FORGE_IDENTITY",
    ] {
        assert!(
            exec.windows(2).any(|pair| pair == ["--env", name]),
            "{name}: {exec:?}"
        );
    }
    // The Kind itself runs inside, in the pane's terminal, with nothing in between.
    let tail = &exec[exec.len() - 6..];
    assert_eq!(
        *tail,
        ["dev", "--", "claude", "--model", "sonnet", "Fix it."][..]
    );
    for call in &calls {
        assert!(
            !call.iter().any(|arg| arg.contains(token.as_str())),
            "{call:?}"
        );
        for pair in call.windows(2).filter(|pair| pair[0] == "--env") {
            assert!(!pair[1].contains('='), "{call:?}");
        }
    }

    let tab = &herdr.params("tab.create")[0];
    assert_eq!(tab["env"]["FORGE_IDENTITY"], token.as_str());
    let shown: Value = world.person().json(&["show", "fixer"]);
    let start = &shown["start"];
    assert_eq!(start["state"], "started");
    assert_eq!(start["terminal"], "herdr");
    assert_eq!(start["workshop"], "dev");
    assert_eq!(start["place"]["herdr_tab"], TAB);
    assert_eq!(start["place"]["herdr_pane"], PANE);
}

#[test]
fn a_workshop_tab_gets_the_profile_to_forward_inside_and_no_other_forge_variable() {
    let (world, workshop, herdr, _shell) = world();
    world
        .in_herdr()
        .env("FORGE_HOME", "/forge")
        .env("FORGE_PROFILE", "work")
        .env("FORGE_RECORDS_DIR", "/records")
        .run(&start("fixer", &["--prompt", "Fix it."]))
        .ok();
    world.record("s1");
    let env = &herdr.params("tab.create")[0]["env"];
    let forge: Vec<&str> = env
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .filter(|name| name.starts_with("FORGE_"))
        .collect();
    assert_eq!(
        forge,
        [
            "FORGE_CREW_LABEL",
            "FORGE_CREW_START",
            "FORGE_IDENTITY",
            "FORGE_PROFILE"
        ]
    );
    assert_eq!(env["FORGE_PROFILE"], "work");
    let calls = workshop.calls();
    let exec = calls
        .iter()
        .find(|call| call.contains(&"Fix it.".to_owned()))
        .expect("the launch's workshop exec");
    assert!(
        exec.windows(2)
            .any(|pair| pair == ["--env", "FORGE_PROFILE"]),
        "{exec:?}"
    );
}

/// Refused before any Start exists: nothing is reserved, no tab opened, and the workshop is only
/// looked at.
#[track_caller]
fn refused_before_a_start(world: &World, workshop: &FakeWorkshop, herdr: &FakeHerdr) -> String {
    let message = world
        .in_herdr()
        .run(&start("fixer", &[]))
        .refused(1, "workshop-refused");
    assert_eq!(
        world.person().json(&["agents", "--all"]),
        serde_json::json!({"agents": []})
    );
    assert!(herdr.params("tab.create").is_empty());
    for call in workshop.calls() {
        assert!(
            ["info", "list", "connections", "exec"].contains(&call[0].as_str()),
            "{call:?}"
        );
    }
    message
}

#[test]
fn a_workshop_with_no_tunnel_to_the_herdr_is_refused_with_the_fix() {
    let (world, workshop, herdr, _shell) = world();
    workshop.define(&[("tool", "$HOME/tool.sock")]);
    let message = refused_before_a_start(&world, &workshop, &herdr);
    assert_eq!(
        message,
        format!(
            "workshop dev's definition {} gives no system tunnel slot the herdr socket {} as \
             its endpoint, so the Agent could not reach herdr. Add such a slot to the \
             definition and connect it, or start the Agent headless.\n\
             hint: forge-crew start --terminal headless\n",
            world.root().join(".workshop/dev.yaml").display(),
            world.herdr_socket().display()
        )
    );
}

#[test]
fn a_tunnel_to_the_herdr_that_is_not_connected_is_refused_with_the_fix() {
    let (world, workshop, herdr, _shell) = world();
    workshop.connect(&[]);
    let message = refused_before_a_start(&world, &workshop, &herdr);
    assert_eq!(
        message,
        format!(
            "the tunnel from the herdr socket {} to workshop dev's system slot herdr is not \
             connected. Connect its plug to the slot once; the connection survives stopping the \
             workshop.\n\
             hint: workshop connect dev/<sdk>:<plug> dev/system:herdr\n",
            world.herdr_socket().display()
        )
    );
}

#[test]
fn a_headless_start_in_the_workshop_needs_no_tunnel_to_the_herdr() {
    let (world, workshop, herdr, _shell) = world();
    workshop.define(&[]);
    world
        .in_herdr()
        .run(&start("worker", &["--terminal", "headless"]))
        .ok();
    world.record("s1");
    assert!(herdr.methods().is_empty(), "{:?}", herdr.methods());
}

#[test]
fn an_agent_herdr_no_longer_shows_is_ended_asking_herdr_only() {
    let (world, workshop, herdr, _shell) = world();
    world.in_herdr().run(&start("fixer", &[])).ok();
    // The launch's `workshop exec` is recorded once the Kind runs, which may be after `start`.
    world.record("s1");
    let before = workshop.calls().len();
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "started");

    herdr.drop_agents();
    let shown: Value = world.person().json(&["show", "fixer"]);
    assert_eq!(shown["start"]["state"], "ended");
    assert!(shown["start"]["ended_at"].is_i64());
    assert_eq!(workshop.calls().len(), before, "{:?}", workshop.calls());
}

#[test]
fn stop_closes_the_tab_and_leaves_the_workshop_alone() {
    let (world, workshop, herdr, _shell) = world();
    world.in_herdr().run(&start("fixer", &[])).ok();
    let record = world.record("s1");
    let before = workshop.calls().len();

    assert_eq!(world.person().run(&["stop", "fixer"]).ok(), "s1 stopped\n");
    assert_eq!(
        herdr.params("tab.close"),
        [serde_json::json!({"tab_id": TAB})]
    );
    assert!(!record.alive());
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "stopped");
    assert_eq!(workshop.calls().len(), before);
}
