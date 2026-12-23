//! What `start` says became of a headless Start, and what lasts after it.
use crate::support::World;
use forge_crew::Limits;
use serde_json::Value;

fn headless<'a>(label: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    [
        &[
            "start",
            "claude",
            "--label",
            label,
            "--terminal",
            "headless",
        ][..],
        extra,
    ]
    .concat()
}

#[test]
fn a_kind_that_exits_at_once_with_nothing_logged_failed_with_its_exit_status() {
    let world = World::new();
    let message = world
        .person()
        .env("FAKE_KIND_CUE", "exit:3")
        .run(&headless("quick", &[]))
        .refused(1, "failed");
    assert_eq!(
        message,
        "s1 failed, and nothing of it runs: it ended at once with exit status 3, and wrote nothing \
         to its log.\nhint: forge-crew show s1\n"
    );
    let shown: Value = world.person().json(&["show", "quick"]);
    assert_eq!(shown["start"]["id"], "s1");
    assert_eq!(shown["start"]["state"], "failed");
    assert_eq!(
        shown["start"]["reason"],
        "it ended at once with exit status 3, and wrote nothing to its log"
    );
    assert!(shown["start"]["settled_at"].is_i64());
    assert_eq!(
        world.person().json(&["agents"]),
        serde_json::json!({"agents": []})
    );

    let json = world
        .person()
        .env("FAKE_KIND_CUE", "exit:3")
        .run(&headless("again", &["--json"]))
        .refused_json(1, "failed");
    assert!(json.starts_with("s2 failed, "), "{json}");
}

#[test]
fn a_kind_that_writes_and_ends_at_once_started_and_its_log_says_what_it_did() {
    let world = World::new();
    let shown = world
        .person()
        .env("FAKE_KIND_CUE", "say-exit:0")
        .run(&headless("talker", &[]))
        .ok();
    assert!(
        shown.starts_with("s1 started in headless, process group "),
        "{shown}"
    );
    assert_eq!(
        world.person().run(&["logs", "s1"]).ok(),
        "the fake claude says hello\n"
    );
    assert_eq!(
        world.person().json(&["logs", "talker"]),
        serde_json::json!({"start": "s1", "log": "the fake claude says hello\n"})
    );
}

#[test]
fn a_fake_slow_to_exec_is_recognised_once_its_record_is_returned() {
    let world = World::new();
    world
        .person()
        .env("FAKE_KIND_CUE", "late-stay")
        .run(&headless("slow", &[]))
        .ok();
    assert!(world.record("s1").alive());
}

#[test]
fn a_fake_cued_to_exit_is_not_waited_for_once_it_has_recorded_itself() {
    let world = World::new();
    for (start, cue) in [("s1", "exit:3"), ("s2", "say-exit:0")] {
        // What `start` says of a Kind that exits at once is for other tests.
        world
            .person()
            .env("FAKE_KIND_CUE", cue)
            .run(&headless("brief", &[]));
        // Waiting for it to be alive would last until the limit, and fail.
        world.record_within(start, std::time::Duration::from_secs(5));
    }
}

#[test]
fn a_fake_a_test_ends_no_longer_runs_once_end_has_returned() {
    let world = World::new();
    world.person().run(&headless("brief", &[])).ok();
    let record = world.record("s1");
    assert!(record.runs());
    record.end();
    // Looked at once: a process that has only been sent SIGKILL takes longer than this to end.
    assert!(!record.runs());
}

#[test]
fn the_agent_survives_the_cli_exiting_and_the_daemon_restarting() {
    let mut world = World::new();
    let started: Value = world.person().json(&headless("stayer", &[]));
    assert_eq!(started["start"]["state"], "started");
    let record = world.record("s1");
    assert_eq!(
        started["start"]["place"]["process_group"],
        Value::from(record.pid)
    );
    assert!(started["start"]["place"]["process_started"].is_string());
    assert!(record.alive());
    // Detached: it leads its own session and process group, away from the Caller's terminal.
    assert_eq!(record.group_and_session(), (record.pid, record.pid));

    world.stop();
    world.start(Limits::default());
    assert!(record.alive());
    let listed: Value = world.person().json(&["agents"]);
    assert_eq!(listed["agents"][0]["id"], "s1");
    assert_eq!(listed["agents"][0]["state"], "started");
    let line = world.person().run(&["agents"]).ok();
    assert_eq!(
        line,
        format!(
            "s1  stayer  claude  headless, process group {}  started\n",
            record.pid
        )
    );
}

#[test]
fn show_describes_the_start() {
    let world = World::new();
    world
        .person()
        .run(&headless("viewer", &["--", "--model", "opus"]))
        .ok();
    let record = world.record("s1");
    let shown: Value = world.person().json(&["show", "s1"]);
    let start = &shown["start"];
    assert_eq!(start["label"], "viewer");
    assert_eq!(start["kind"], "claude");
    assert_eq!(start["terminal"], "headless");
    assert_eq!(start["caller"], serde_json::json!({"kind": "operator"}));
    assert_eq!(
        start["native_flags"],
        serde_json::json!(["--model", "opus"])
    );
    assert_eq!(start["account_folder"], Value::Null);
    assert_eq!(start["working_folder"], world.work().to_str().unwrap());

    let text = world.person().run(&["show", "viewer"]).ok();
    let principal = start["principal"].as_str().unwrap();
    for line in [
        "s1 started\n".to_owned(),
        "label      viewer\n".to_owned(),
        "kind       claude\n".to_owned(),
        format!("principal  {principal}\n"),
        "caller     the Operator\n".to_owned(),
        format!("place      headless, process group {}\n", record.pid),
        "flags      [\"--model\",\"opus\"]\n".to_owned(),
        "account    default\n".to_owned(),
    ] {
        assert!(text.contains(&line), "no {line:?} in {text}");
    }
    assert!(text.contains("\nreserved   20"), "{text}");
}

#[test]
fn a_host_agent_is_recorded_as_one() {
    let world = World::new();
    world
        .person()
        .env("AI_AGENT", "1")
        .run(&headless("helper", &[]))
        .ok();
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(
        shown["start"]["caller"],
        serde_json::json!({"kind": "host-agent", "session": null, "unchecked_token": false})
    );
}

#[test]
fn every_start_has_a_principal_of_its_own() {
    let world = World::new();
    world.person().run(&headless("one", &[])).ok();
    world.person().run(&headless("two", &[])).ok();
    let (one, two) = (world.record("s1"), world.record("s2"));
    assert_ne!(one.env["FORGE_IDENTITY"], two.env["FORGE_IDENTITY"]);
    let principal = |start: &str| {
        let shown: Value = world.person().json(&["show", start]);
        shown["start"]["principal"].as_str().unwrap().to_owned()
    };
    assert_ne!(principal("s1"), principal("s2"));
}

#[test]
fn the_working_folder_is_cwd() {
    let world = World::new();
    let folder = world.work().join("app");
    std::fs::create_dir(&folder).unwrap();
    world
        .person()
        .run(&headless("worker", &["--cwd", "app"]))
        .ok();
    assert_eq!(world.record("s1").cwd, folder);
}

#[test]
fn refusals_come_before_any_start_exists() {
    let world = World::new();
    let missing = world
        .person()
        .run(&headless("lost", &["--cwd", "nowhere"]))
        .refused(1, "folder-missing");
    assert!(
        missing.starts_with("the working folder ~/work/nowhere cannot be found ("),
        "{missing}"
    );

    std::fs::remove_file(world.work().parent().unwrap().join("bin/claude")).unwrap();
    let message = world
        .person()
        .run(&headless("absent", &[]))
        .refused(1, "kind-missing");
    assert_eq!(
        message,
        "claude is not on PATH, so no claude Agent can be started.\n"
    );

    let message = world
        .person()
        .run(&["start", "pi", "--label", "tabbed"])
        .refused(1, "refused");
    assert!(message.starts_with("no herdr is known"), "{message}");

    world
        .person()
        .run(&headless("both", &["--prompt", "a", "--prompt-file", "-"]))
        .refused(2, "usage");

    assert_eq!(
        world.person().json(&["agents", "--all"]),
        serde_json::json!({"agents": []})
    );
    assert_eq!(
        world.person().run(&["agents", "--all"]).ok(),
        "crew has started no Agent.\n"
    );
}

#[test]
fn an_unknown_start_or_label_is_refused() {
    let world = World::new();
    for selector in ["s7", "nobody"] {
        for command in ["show", "logs"] {
            world
                .person()
                .run(&[command, selector, "--json"])
                .refused_json(1, "unknown-start");
        }
    }
    let message = world
        .person()
        .run(&["show", "nobody"])
        .refused(1, "unknown-start");
    assert_eq!(
        message,
        "no Start has the Label nobody.\nhint: forge-crew agents --all\n"
    );
}

#[test]
fn logs_follow_prints_what_the_agent_writes_until_its_group_has_gone() {
    let world = World::new();
    world
        .person()
        .env("FAKE_KIND_CUE", "say-stay")
        .run(&headless("worker", &[]))
        .ok();
    let record = world.record("s1");
    let follow = world
        .person()
        .command(&["logs", "worker", "--follow"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    record.end();
    let ran = crate::support::Ran::from(follow.wait_with_output().unwrap());
    assert_eq!(ran.ok(), "the fake claude is at work\n");

    let json: Value = serde_json::from_str(
        &world
            .person()
            .run(&["logs", "s1", "--follow", "--json"])
            .ok(),
    )
    .unwrap();
    assert_eq!(
        json,
        serde_json::json!({"start": "s1", "log": "the fake claude is at work\n"})
    );
}
