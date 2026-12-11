//! The checks and records every Start goes through: native flags, the account folder and its
//! trust, Labels, `--as`, the Caller, and retries.
use crate::support::{Loses, Proxy, World, arg};
use forge_crew::Limits;
use serde_json::{Value, json};
use std::{fs, time::Duration};

fn headless<'a>(kind: &'a str, label: &'a str, extra: &[&'a str]) -> Vec<&'a str> {
    [
        &["start", kind, "--label", label, "--terminal", "headless"][..],
        extra,
    ]
    .concat()
}

fn no_start_exists(world: &World) {
    assert_eq!(
        world.person().json(&["agents", "--all"]),
        json!({"agents": []})
    );
}

fn principal(world: &World, start: &str) -> String {
    let shown: Value = world.person().json(&["show", start]);
    shown["start"]["principal"].as_str().unwrap().to_owned()
}

#[test]
fn native_flags_that_clash_are_refused_with_their_fix() {
    let world = World::new();
    let refused = |kind: &str, flags: &[&str]| {
        world
            .person()
            .run(&headless(kind, "flagged", &[&["--"][..], flags].concat()))
            .refused(1, "flag-refused")
    };
    let prompt = "an argument of claude that is no flag would be read as a prompt. Give the \
                  prompt with --prompt or --prompt-file, and the value of a flag crew does not \
                  know after a = in the same argument, as --flag=value.\n";
    assert_eq!(refused("claude", &["review this"]), prompt);
    // An unknown flag's value apart from it reads as a prompt too.
    assert_eq!(refused("claude", &["--unknown", "value"]), prompt);
    assert!(refused("claude", &["--model", "opus", "--", "x"]).starts_with("a second -- would be"),);
    for print in ["-p", "--print", "--output-format"] {
        assert_eq!(
            refused("claude", &[print]),
            format!(
                "{print} is not allowed after --: crew runs claude as --terminal says. Leave it \
                 out; --terminal headless runs its one-shot mode.\n"
            )
        );
    }
    assert_eq!(
        refused("pi", &["--api-key", "sk-secret"]),
        "--api-key is not allowed after --: crew stores and shows native flags, so it would keep \
         the key. Leave the key in pi's account folder or environment.\n"
    );
    assert_eq!(
        refused("claude", &["--model"]),
        "--model after -- needs a value.\n"
    );
    no_start_exists(&world);

    // Session flags, known valued flags and unknown flags written with = are the Kind's own.
    world
        .person()
        .run(&headless(
            "claude",
            "flagged",
            &[
                "--",
                "--resume",
                "abc",
                "--model",
                "opus",
                "--unknown=value",
            ],
        ))
        .ok();
    assert_eq!(
        world.record("s1").args[..6],
        [
            "--resume",
            "abc",
            "--model",
            "opus",
            "--unknown=value",
            "-p"
        ]
    );
}

#[test]
fn a_folder_the_account_has_not_trusted_is_refused_unless_the_check_is_skipped() {
    let world = World::new();
    let elsewhere = world.root().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    for (kind, account) in [("claude", "~/.claude"), ("pi", "~/.pi/agent")] {
        let message = world
            .person()
            .run(&headless(kind, "outside", &["--cwd", arg(&elsewhere)]))
            .refused(1, "folder-untrusted");
        assert_eq!(
            message,
            format!(
                "{kind} has not trusted {} in {account}, so the Agent would stop at a trust \
                 prompt nobody sees. Tell your user, who can trust it by starting {kind} there \
                 once, or pass --skip-trust-check.\n",
                elsewhere.display()
            )
        );
    }
    no_start_exists(&world);

    // A folder inside a trusted one is trusted.
    fs::create_dir(world.work().join("app")).unwrap();
    world
        .person()
        .run(&headless("claude", "inside", &["--cwd", "app"]))
        .ok();
    world
        .person()
        .run(&headless(
            "claude",
            "skipper",
            &["--cwd", arg(&elsewhere), "--skip-trust-check"],
        ))
        .ok();
    // Pi's flags that decide trust themselves need no record.
    world
        .person()
        .run(&headless(
            "pi",
            "approver",
            &["--cwd", arg(&elsewhere), "--", "--approve"],
        ))
        .ok();
    assert_eq!(world.record("s3").cwd, elsewhere);
}

#[test]
fn the_account_folder_is_the_flag_else_the_callers_variable_else_the_default() {
    let world = World::new();
    let given = world.root().join("accounts/work");
    fs::create_dir_all(&given).unwrap();
    World::trust(&given.join(".claude.json"), "claude", &world.work());
    let from_env = world.root().join("accounts/env");
    fs::create_dir_all(&from_env).unwrap();
    World::trust(&from_env.join("trust.json"), "pi", &world.work());

    world
        .person()
        .env("CLAUDE_CONFIG_DIR", &from_env)
        .run(&headless(
            "claude",
            "flagged",
            &["--account", "../accounts/work"],
        ))
        .ok();
    world
        .person()
        .env("PI_CODING_AGENT_DIR", &from_env)
        .run(&headless("pi", "inherited", &[]))
        .ok();
    world.person().run(&headless("claude", "plain", &[])).ok();

    assert_eq!(
        world.record("s1").env["CLAUDE_CONFIG_DIR"],
        given.to_str().unwrap()
    );
    assert_eq!(
        world.record("s2").env["PI_CODING_AGENT_DIR"],
        from_env.to_str().unwrap()
    );
    assert!(!world.record("s3").env.contains_key("CLAUDE_CONFIG_DIR"));
    let account = |start: &str| {
        let shown: Value = world.person().json(&["show", start]);
        shown["start"]["account_folder"].clone()
    };
    assert_eq!(account("s1"), given.to_str().unwrap());
    assert_eq!(account("s2"), from_env.to_str().unwrap());
    assert_eq!(account("s3"), Value::Null);
    let text = world.person().run(&["show", "s1"]).ok();
    assert!(
        text.contains(&format!("\naccount    {}\n", given.display())),
        "{text}"
    );

    // The account's own trust file decides: the given account has not trusted elsewhere.
    let elsewhere = world.root().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    let message = world
        .person()
        .run(&headless(
            "claude",
            "outside",
            &["--account", arg(&given), "--cwd", arg(&elsewhere)],
        ))
        .refused(1, "folder-untrusted");
    assert!(message.contains(" in ~/accounts/work, "), "{message}");
}

#[test]
fn a_label_is_short_lowercase_and_names_one_running_agent() {
    let world = World::new();
    let long = "a".repeat(33);
    for label in [
        "Reviewer",
        "s12",
        "9lives",
        "lint me",
        "",
        "läuft",
        long.as_str(),
    ] {
        let message = world
            .person()
            .run(&headless("claude", label, &[]))
            .refused(1, "label-invalid");
        assert!(
            message.ends_with(
                " is no Label: it is 1 to 32 lowercase letters, digits and dashes, starting \
                 with a letter, and no Start id such as s12.\n"
            ),
            "{message}"
        );
    }
    no_start_exists(&world);

    world.person().run(&headless("claude", "a-1", &[])).ok();
    assert_eq!(
        world
            .person()
            .run(&headless("pi", "a-1", &[]))
            .refused(1, "label-taken"),
        "the Label a-1 names s1, which is started. Choose another Label, or stop s1 first.\n\
         hint: forge-crew show s1\n"
    );

    // A Label whose Start failed is free again.
    world
        .person()
        .env("FAKE_KIND_CUE", "exit:3")
        .run(&headless("claude", "flaky", &[]))
        .refused(1, "failed");
    world.person().run(&headless("claude", "flaky", &[])).ok();
    assert_eq!(world.record("s3").env["FORGE_CREW_LABEL"], "flaky");
}

#[test]
fn as_gives_a_new_agent_a_principal_crew_issued_before_and_not_running() {
    let world = World::new();
    let stranger = "0f8fad5b-d9cb-469f-a165-70867728950e";
    assert_eq!(
        world
            .person()
            .run(&headless("claude", "again", &["--as", stranger]))
            .refused(1, "principal-refused"),
        format!(
            "crew never issued the Principal {stranger}, so it cannot start an Agent as it.\n\
             hint: forge-crew agents --all\n"
        )
    );
    no_start_exists(&world);

    world.person().run(&headless("claude", "first", &[])).ok();
    let running = principal(&world, "s1");
    assert_eq!(
        world
            .person()
            .run(&headless("claude", "second", &["--as", &running]))
            .refused(1, "principal-refused"),
        format!(
            "the Principal {running} acts in s1, which is started: two Agents never act as one \
             Principal.\nhint: forge-crew show s1\n"
        )
    );

    world
        .person()
        .env("FAKE_KIND_CUE", "exit:3")
        .run(&headless("claude", "crashed", &[]))
        .refused(1, "failed");
    let crashed = principal(&world, "s2");
    world
        .person()
        .run(&["identity", "rotate", "--operator"])
        .ok();
    world
        .person()
        .run(&headless("claude", "crashed", &["--as", &crashed]))
        .ok();
    assert_eq!(principal(&world, "s3"), crashed);

    let shown = world.person().run(&["identity", "key"]).ok();
    let key = shown.lines().next().unwrap().parse().unwrap();
    let token = &world.record("s3").env["FORGE_IDENTITY"];
    let checked = forge_identity::check(token, &[key], std::time::SystemTime::now()).unwrap();
    assert_eq!(checked.principal.to_string(), crashed);
    assert_eq!(checked.start.as_deref(), Some("s3"));
}

#[test]
fn the_caller_is_recorded_a_crew_agent_as_parent_and_the_operator_with_none() {
    let world = World::new();
    world.person().run(&headless("claude", "parent", &[])).ok();
    let token = world.record("s1").env["FORGE_IDENTITY"].clone();
    let parent = principal(&world, "s1");
    world
        .person()
        .env("FORGE_IDENTITY", &token)
        .env("AI_AGENT", "claude-code_2.1.333_agent")
        .run(&headless("pi", "child", &[]))
        .ok();

    let shown: Value = world.person().json(&["show", "s2"]);
    assert_eq!(
        shown["start"]["caller"],
        json!({"kind": "agent", "parent_principal": parent, "parent_start": "s1"})
    );
    let text = world.person().run(&["show", "child"]).ok();
    assert!(
        text.contains(&format!(
            "\ncaller     the Agent of s1 (Principal {parent}), its Parent\n"
        )),
        "{text}"
    );
    let text = world.person().run(&["show", "parent"]).ok();
    assert!(text.contains("\ncaller     the Operator\n"), "{text}");
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["caller"], json!({"kind": "operator"}));
}

#[test]
fn a_host_agent_is_recorded_with_its_session_and_any_token_crew_cannot_check() {
    let world = World::new();
    world.person().run(&headless("claude", "parent", &[])).ok();
    let token = world.record("s1").env["FORGE_IDENTITY"].clone();
    world
        .person()
        .env("AI_AGENT", "claude-code_2.1.333_agent")
        .env("CLAUDE_CODE_SESSION_ID", "5c3e-session")
        .run(&headless("claude", "helper", &[]))
        .ok();
    world
        .person()
        .run(&["identity", "rotate", "--operator"])
        .ok();
    world
        .person()
        .env("FORGE_IDENTITY", &token)
        .env("AI_AGENT", "pi")
        .env("PI_SESSION_ID", "pi-77")
        .run(&headless("claude", "orphan", &[]))
        .ok();

    let caller = |start: &str| {
        let shown: Value = world.person().json(&["show", start]);
        shown["start"]["caller"].clone()
    };
    assert_eq!(
        caller("s2"),
        json!({"kind": "host-agent", "session": "5c3e-session", "unchecked_token": false})
    );
    assert_eq!(
        caller("s3"),
        json!({"kind": "host-agent", "session": "pi-77", "unchecked_token": true})
    );
    let text = world.person().run(&["show", "s3"]).ok();
    assert!(
        text.contains(
            "\ncaller     a host agent crew did not start, session pi-77, with a token crew could \
             not check\n"
        ),
        "{text}"
    );
}

#[test]
fn a_retried_reserve_finds_the_same_start_and_starts_it_once() {
    let world = World::new();
    let proxy = Proxy::new(
        world.root().join("proxy"),
        world.socket(),
        Loses::FirstAnswerTo("/starts/reserve"),
    );
    world
        .person()
        .env("FORGE_CREW_DIR", proxy.directory())
        .run(&headless("claude", "retried", &[]))
        .ok();
    world.record("s1");
    let listed: Value = world.person().json(&["agents", "--all"]);
    assert_eq!(listed["agents"].as_array().unwrap().len(), 1, "{listed}");
    assert_eq!(listed["agents"][0]["state"], "started");
}

#[test]
fn a_retried_settle_returns_the_state_stored() {
    let world = World::new();
    let proxy = Proxy::new(
        world.root().join("proxy"),
        world.socket(),
        Loses::FirstAnswerTo("/starts/settle"),
    );
    let started: Value = serde_json::from_str(
        &world
            .person()
            .env("FORGE_CREW_DIR", proxy.directory())
            .run(&headless("claude", "settled", &["--json"]))
            .ok(),
    )
    .unwrap();
    assert_eq!(started["start"]["id"], "s1");
    assert_eq!(started["start"]["state"], "started");
    let listed: Value = world.person().json(&["agents", "--all"]);
    assert_eq!(listed["agents"].as_array().unwrap().len(), 1, "{listed}");
}

#[test]
fn a_start_never_settled_reads_uncertain_once_the_launch_deadline_has_passed() {
    let mut world = World::without_daemon();
    world.start(Limits {
        launch: Duration::from_millis(300),
        ..Limits::default()
    });
    // The CLI reserves, and then never reaches the daemon again: it tries for as long as it
    // waits for an unavailable daemon, which is longer than the deadline.
    let proxy = Proxy::new(
        world.root().join("proxy"),
        world.socket(),
        Loses::Every("/starts/report-place"),
    );
    let message = world
        .person()
        .env("FORGE_CREW_DIR", proxy.directory())
        .run(&headless("claude", "lost", &[]))
        .refused(7, "uncertain");
    assert!(message.starts_with("s1 may be running"), "{message}");
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "uncertain");
    assert_eq!(
        shown["start"]["reason"],
        "the CLI never said what became of it"
    );
    let listed: Value = world.person().json(&["agents"]);
    assert_eq!(listed["agents"][0]["state"], "uncertain");
    // Still Running: its Label stays taken.
    world
        .person()
        .run(&headless("claude", "lost", &[]))
        .refused(1, "label-taken");
}

#[test]
fn prompt_and_prompt_file_are_exclusive() {
    let world = World::new();
    let message = world
        .person()
        .run(&headless(
            "claude",
            "both",
            &["--prompt", "a", "--prompt-file", "-"],
        ))
        .refused(2, "usage");
    assert!(
        message.contains("--prompt") && message.contains("--prompt-file"),
        "{message}"
    );
    no_start_exists(&world);
}

#[test]
fn an_unsettled_start_seen_running_after_the_deadline_is_started() {
    let mut world = World::without_daemon();
    world.start(Limits {
        launch: Duration::from_millis(300),
        ..Limits::default()
    });
    // The CLI records where the Agent runs, and then never says what became of it.
    let proxy = Proxy::new(
        world.root().join("proxy"),
        world.socket(),
        Loses::Every("/starts/settle"),
    );
    world
        .person()
        .env("FORGE_CREW_DIR", proxy.directory())
        .run(&headless("claude", "quiet", &[]))
        .refused(6, "daemon-unavailable");
    let record = world.record("s1");
    assert!(record.alive());
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["state"], "started");
    assert_eq!(shown["start"]["reason"], Value::Null);

    // Once its Agent has gone, it is Ended.
    record.end();
    let shown: Value = world.person().json(&["show", "quiet"]);
    assert_eq!(shown["start"]["state"], "ended");
}

#[test]
fn start_help_warns_that_it_can_widen_permissions() {
    let world = World::without_daemon();
    let help = world.person().run(&["start", "--help"]).ok();
    for warning in [
        "can widen permissions and multiply Agents",
        "keep it off permission allowlists",
        "no wider a permission mode than your own unless your user said so",
        "stay in shell history",
    ] {
        assert!(help.contains(warning), "{warning}: {help}");
    }
}
