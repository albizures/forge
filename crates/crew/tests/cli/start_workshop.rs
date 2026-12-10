//! `start --isolation workshop:<name> --terminal headless`: the CLI checks the workshop without
//! changing it, the launcher runs the Kind inside through `workshop exec`, and observation and
//! `stop` reach inside the same way.
use crate::support::{FakeWorkshop, World, arg};
use forge_crew::Limits;
use forge_identity::{PublicKey, check};
use serde_json::Value;
use std::{fs, time::Duration, time::SystemTime};

/// A World with a Ready workshop that has the one tunnel crew's config requires, connected.
fn world() -> (World, FakeWorkshop) {
    let world = World::new();
    let workshop = world.workshop();
    let endpoint = world.root().join("tool.sock");
    fs::write(&endpoint, "").unwrap();
    world.config(&format!(
        "[workshop.env]\nTOOL_DIR = \"/home/workshop/.tool\"\n\n[[workshop.tunnel]]\nslot = \
         \"tool\"\nendpoint = \"{}\"\n",
        endpoint.display()
    ));
    workshop.define(&[("tool", "$HOME/tool.sock")]);
    workshop.connect(&["tool"]);
    (world, workshop)
}

fn start<'a>(label: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    [
        &[
            "start",
            "claude",
            "--label",
            label,
            "--terminal",
            "headless",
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

/// What no `workshop` command crew runs may be: one that changes a workshop.
#[track_caller]
fn only_looked_and_ran(workshop: &FakeWorkshop) {
    for call in workshop.calls() {
        assert!(
            ["info", "list", "connections", "exec"].contains(&call[0].as_str()),
            "{call:?}"
        );
    }
}

#[test]
fn the_kind_runs_inside_with_its_variables_passed_by_name() {
    let (world, workshop) = world();
    let prompt = "Review it.\n\nThen say \"done\".\n";
    let shown = world
        .person()
        .env("FORGE_PROFILE", "default")
        .run(&start(
            "reviewer",
            &["--prompt", prompt, "--", "--model", "sonnet"],
        ))
        .ok();
    let record = world.record("s1");
    assert!(
        shown.starts_with("s1 started in headless in workshop dev"),
        "{shown}"
    );

    assert_eq!(record.args, ["--model", "sonnet", "-p", prompt]);
    assert_eq!(record.cwd, world.work());
    let token = &record.env["FORGE_IDENTITY"];
    let checked = check(token, &[public_key(&world)], SystemTime::now()).unwrap();
    assert_eq!(checked.start.as_deref(), Some("s1"));
    assert_eq!(record.env["FORGE_CREW_LABEL"], "reviewer");
    assert_eq!(record.env["FORGE_CREW_START"], "s1");
    assert_eq!(record.env["FORGE_PROFILE"], "default");
    assert_eq!(record.env["TOOL_DIR"], "/home/workshop/.tool");
    // Nothing else of the Caller's environment goes in.
    assert!(!record.env.contains_key("TZ"), "{:?}", record.env);
    assert!(!record.env.contains_key("HOME"), "{:?}", record.env);

    let calls = workshop.calls();
    let exec = calls
        .iter()
        .find(|call| call.contains(&"--model".to_owned()))
        .expect("the launch's workshop exec");
    let root = world.root();
    let work = world.work();
    assert_eq!(
        exec[..6],
        ["exec", "-p", arg(&root), "-w", arg(&work), "--env"]
    );
    for name in [
        "FORGE_IDENTITY",
        "FORGE_CREW_LABEL",
        "FORGE_CREW_START",
        "TOOL_DIR",
        "FORGE_PROFILE",
    ] {
        assert!(
            exec.windows(2).any(|pair| pair == ["--env", name]),
            "{name}: {exec:?}"
        );
    }
    for call in &calls {
        assert!(
            !call.iter().any(|arg| arg.contains(token.as_str())),
            "{call:?}"
        );
        for pair in call.windows(2).filter(|pair| pair[0] == "--env") {
            assert!(!pair[1].contains('='), "{call:?}");
        }
    }
    only_looked_and_ran(&workshop);

    let shown: Value = world.person().json(&["show", "s1"]);
    let start = &shown["start"];
    assert_eq!(start["state"], "started");
    assert_eq!(start["workshop"], "dev");
    assert_eq!(start["place"]["workshop_group"], record.pid);
    assert!(start["place"]["workshop_started"].is_string());
    assert_eq!(start["place"]["project_folder"], arg(&root));
    assert_eq!(
        start["place"]["workshop_program"],
        arg(&root.join("bin/workshop"))
    );
}

/// Refused before any Start exists: nothing is reserved, and the workshop is only looked at.
#[track_caller]
fn refused_before_a_start(
    world: &World,
    workshop: &FakeWorkshop,
    extra: &[&str],
    failure: &str,
) -> String {
    let ran = world.person().run(&start("worker", extra));
    let code = if failure == "workshop-unavailable" {
        6
    } else {
        1
    };
    let message = ran.refused(code, failure);
    assert_eq!(
        world.person().json(&["agents", "--all"]),
        serde_json::json!({"agents": []})
    );
    only_looked_and_ran(workshop);
    message
}

#[test]
fn a_workshop_that_is_not_ready_is_refused_with_the_fix() {
    let (world, workshop) = world();
    workshop.status("Stopped");
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-refused");
    assert_eq!(
        message,
        "workshop dev is Stopped, not Ready. Start it, or wait until it is Ready.\n\
         hint: workshop start dev\n"
    );
    workshop.status("Pending");
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-refused");
    assert!(message.ends_with("hint: workshop info dev\n"), "{message}");
}

#[test]
fn a_workshop_that_does_not_exist_is_refused_with_the_fix() {
    let (world, workshop) = world();
    workshop.remove();
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-refused");
    assert!(
        message.starts_with("workshop info dev failed (error: workshop \"dev\" not found)"),
        "{message}"
    );
    assert!(
        message.ends_with("hint: workshop launch dev\n"),
        "{message}"
    );
}

#[test]
fn a_missing_required_endpoint_refuses_the_start() {
    // The endpoint stands for a socket that is there only while what serves it is on, such as a
    // Restricted Socket.
    let (world, workshop) = world();
    let endpoint = world.root().join("tool.sock");
    fs::remove_file(&endpoint).unwrap();
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-refused");
    assert_eq!(
        message,
        format!(
            "the host endpoint {} of the tunnel crew's config requires for slot tool does not \
             exist, so whatever serves it is off. Turn it on, then try again.\n",
            endpoint.display()
        )
    );
}

#[test]
fn a_definition_that_points_the_slot_elsewhere_is_refused() {
    let (world, workshop) = world();
    workshop.define(&[("tool", "$XDG_RUNTIME_DIR/other.sock")]);
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-refused");
    assert!(
        message.contains("system slot tool to have the host endpoint"),
        "{message}"
    );
    assert!(
        message.contains("gives it $XDG_RUNTIME_DIR/other.sock"),
        "{message}"
    );
    workshop.define(&[]);
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-refused");
    assert!(
        message.contains("has no system tunnel slot of that name"),
        "{message}"
    );
}

#[test]
fn a_tunnel_that_is_not_connected_is_refused_with_the_fix() {
    let (world, workshop) = world();
    workshop.connect(&[]);
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-refused");
    assert_eq!(
        message,
        "the tunnel to workshop dev's system slot tool is not connected. Connect its plug to the \
         slot once; the connection survives stopping the workshop.\n\
         hint: workshop connect dev/<sdk>:<plug> dev/system:tool\n"
    );
}

#[test]
fn folders_missing_inside_are_refused() {
    let (world, workshop) = world();
    let account = world.root().join("accounts/claude");
    fs::create_dir_all(&account).unwrap();
    World::trust(&account.join(".claude.json"), "claude", &world.work());
    workshop.hide(&account);
    let message = refused_before_a_start(
        &world,
        &workshop,
        &["--account", arg(&account)],
        "workshop-refused",
    );
    assert!(
        message.starts_with(&format!(
            "the account folder {} is missing inside workshop dev, which must see it at its host \
             path (Path Parity).",
            account.display()
        )),
        "{message}"
    );
    workshop.hide(&world.work());
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-refused");
    assert!(
        message.starts_with(&format!(
            "the working folder {} is missing inside workshop dev",
            world.work().display()
        )),
        "{message}"
    );
}

#[test]
fn a_kind_missing_inside_is_refused() {
    let (world, workshop) = world();
    workshop.uninstall("claude");
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-refused");
    assert!(
        message.starts_with("claude is not on PATH inside workshop dev. Install it there"),
        "{message}"
    );
}

#[test]
fn a_folder_outside_the_project_is_refused() {
    let (world, workshop) = world();
    let outside = tempfile::tempdir().unwrap();
    let message = refused_before_a_start(
        &world,
        &workshop,
        &["--cwd", arg(outside.path()), "--skip-trust-check"],
        "workshop-refused",
    );
    assert!(
        message.starts_with(&format!(
            "no folder at or above the working folder {} holds .workshop/dev.yaml",
            outside.path().canonicalize().unwrap().display()
        )),
        "{message}"
    );
    // The project is the nearest folder holding the definition, so a folder deeper in it is in.
    let deeper = world.work().join("app");
    fs::create_dir(&deeper).unwrap();
    world
        .person()
        .run(&start(
            "deeper",
            &["--cwd", arg(&deeper), "--skip-trust-check"],
        ))
        .ok();
    assert_eq!(world.record("s1").cwd, deeper);
}

#[test]
fn a_workshop_crew_cannot_reach_is_unavailable() {
    let (world, workshop) = world();
    workshop.down(true);
    let message = refused_before_a_start(&world, &workshop, &[], "workshop-unavailable");
    assert_eq!(
        message,
        "crew cannot tell whether workshop dev is fit for a Start: error: cannot reach \
         workshopd.\nhint: workshop info dev\n"
    );
}

#[test]
fn without_the_workshop_program_nothing_starts_in_a_workshop() {
    let world = World::new();
    let message = world
        .person()
        .run(&start("worker", &[]))
        .refused(6, "workshop-unavailable");
    assert!(message.starts_with("workshop is not on PATH"), "{message}");
}

#[test]
fn a_herdr_tab_in_a_workshop_is_not_supported_yet() {
    let (world, workshop) = world();
    let message = world
        .person()
        .run(&[
            "start",
            "claude",
            "--label",
            "tab",
            "--isolation",
            "workshop:dev",
        ])
        .refused(6, "unsupported");
    assert!(
        message.ends_with("hint: forge-crew start --terminal headless\n"),
        "{message}"
    );
    assert!(workshop.calls().is_empty());
}

#[test]
fn an_isolation_that_is_none_of_these_is_a_usage_error() {
    let world = World::new();
    let message = world
        .person()
        .run(&[
            "start",
            "claude",
            "--label",
            "worker",
            "--isolation",
            "workshop:Dev/x",
        ])
        .refused(2, "usage");
    assert!(message.contains("no workshop name"), "{message}");
}

#[test]
fn a_config_with_an_unknown_key_refuses_starts_and_the_daemon() {
    let (mut world, _workshop) = world();
    world.config("[workshop]\nmounts = []\n");
    let message = world
        .person()
        .run(&start("worker", &[]))
        .refused(1, "refused");
    assert!(
        message.contains("has the unknown key workshop.mounts;"),
        "{message}"
    );
    world.stop();
    let refused = forge_crew::Daemon::start(forge_crew::DaemonConfig {
        directory: world.daemon_directory(),
        limits: Limits::default(),
        build: forge_crew::Build::current(),
    })
    .err()
    .expect("a refusal");
    assert!(
        refused
            .message
            .contains("has the unknown key workshop.mounts;"),
        "{refused:?}"
    );
}

#[test]
fn a_kind_that_ends_at_once_inside_saying_nothing_failed() {
    let (world, _workshop) = world();
    let message = world
        .person()
        .env("FAKE_KIND_CUE", "exit:3")
        .run(&start("worker", &[]))
        .refused(1, "failed");
    assert!(
        message
            .starts_with("s1 failed, and nothing of it runs: it ended at once with exit status 3"),
        "{message}"
    );
}

#[test]
fn an_agent_that_ended_inside_is_ended_when_next_asked() {
    let (world, workshop) = world();
    world
        .person()
        .env("FAKE_KIND_CUE", "say-exit:0")
        .run(&start("brief", &[]))
        .ok();
    let shown: Value = world.person().json(&["show", "brief"]);
    assert_eq!(shown["start"]["state"], "ended");
    only_looked_and_ran(&workshop);
}

#[test]
fn an_unreachable_workshop_leaves_the_state_unchanged() {
    let (world, workshop) = world();
    world.person().run(&start("worker", &[])).ok();
    let record = world.record("s1");
    workshop.down(true);
    record.end();
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "started");
    let listed: Value = world.person().json(&["agents"]);
    assert_eq!(listed["agents"][0]["state"], "started");
    workshop.down(false);
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "ended");
}

#[test]
fn stop_ends_the_agent_inside() {
    let (world, workshop) = world();
    world
        .person()
        .env("FAKE_KIND_CUE", "ignore-term")
        .run(&start("worker", &[]))
        .ok();
    let record = world.record("s1");
    let limits = Limits {
        grace: Duration::from_millis(300),
        ..Limits::default()
    };
    assert_eq!(
        world.person().run_with(limits, &["stop", "worker"]).ok(),
        "s1 stopped\n"
    );
    assert!(!record.alive());
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "stopped");
    let signals: Vec<String> = workshop
        .calls()
        .into_iter()
        .filter(|call| {
            call.len() > 3 && call[call.len() - 2] != "none" && call.contains(&"-c".to_owned())
        })
        .filter_map(|call| call.get(call.len() - 2).cloned())
        .filter(|signal| signal == "TERM" || signal == "KILL")
        .collect();
    assert_eq!(signals, ["TERM", "KILL"]);
    only_looked_and_ran(&workshop);
}

#[test]
fn a_stop_the_workshop_cannot_carry_out_leaves_the_state_unchanged() {
    let (world, workshop) = world();
    world.person().run(&start("worker", &[])).ok();
    let record = world.record("s1");
    workshop.down(true);
    let message = world
        .person()
        .run(&["stop", "s1"])
        .refused(1, "stop-failed");
    assert!(
        message.starts_with(
            "s1 may still be running, and its State is unchanged: SIGTERM could not be sent"
        ),
        "{message}"
    );
    assert!(record.alive());
    workshop.down(false);
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "started");
}
