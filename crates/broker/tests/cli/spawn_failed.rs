//! A Spawn that certainly started nothing.
use crate::support::{Caller, FakeHerdr, Proxy, Shell, World, brief};
use forge_broker::Limits;
use rustix::termios::LocalModes;
use serde_json::{Value, json};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
    mpsc,
};

const SPAWN: [&str; 4] = ["spawn", "claude", "--name", "fixer"];

/// Asserts that nothing is left of the Spawn of `fixer`.
#[track_caller]
fn assert_nothing_kept(world: &World, planner: &Caller) {
    let nobody = "refused: nobody is called fixer. forge-broker agents lists Names.\n";
    assert_eq!(world.person().run(&["agents", "fixer"]).failed(1), nobody);
    let listed = world.person().run(&["agents", "--retired"]).ok();
    assert!(!listed.contains("fixer"), "{listed}");
    let read = world.person().run(&["read", "c1", "--operator"]).failed(1);
    assert_eq!(read, "refused: no Conversation c1.\n");
    let inbox = planner.run(&["inbox"]).ok();
    assert!(!inbox.contains("c1"), "{inbox}");
    // The Name is free.
    let other = world.claude("other");
    other.run(&["register", "--name", "fixer"]).ok();
}

fn refusal() -> Value {
    json!({"error": {"code": "agent_name_taken", "message": "no"}})
}

fn closed(herdr: &FakeHerdr) -> bool {
    herdr.methods().contains(&"tab.close".to_owned())
}

#[test]
fn a_tab_that_herdr_refuses() {
    for operator in [false, true] {
        let world = World::new();
        let herdr = world.herdr();
        herdr.refuse("tab.create", "workspace_not_found");
        let planner = world.parent("planner");
        let failed = if operator {
            let spawn = [&SPAWN[..], &["--operator"]].concat();
            world.operator().run_input(&spawn, "Fix it.").failed(1)
        } else {
            planner.run_input(&SPAWN, "Fix it.").failed(1)
        };
        assert_eq!(
            failed,
            "failed: fixer was not started: herdr refused to open a tab (workspace_not_found). \
             Nothing of it is kept, and its Name is free.\n"
        );
        assert_nothing_kept(&world, &planner);
        assert!(!closed(&herdr));
    }
}

#[test]
fn a_herdr_that_is_gone_by_then() {
    let world = World::new();
    let herdr = world.herdr();
    let socket = world.herdr_socket();
    // It answers which protocol it speaks, and nothing afterwards.
    herdr.before_answering(move |request| {
        if request["method"] == "ping" {
            std::fs::remove_file(&socket).unwrap();
        }
    });
    let planner = world.parent("planner");
    let failed = planner.run_input(&SPAWN, "Fix it.").failed(1);
    assert!(
        failed
            .starts_with("failed: fixer was not started: herdr could not be asked to open a tab."),
        "{failed}"
    );
    assert_nothing_kept(&world, &planner);
}

#[test]
fn a_start_that_herdr_refuses() {
    for code in [
        "agent_pane_not_found",
        "agent_name_taken",
        "invalid_agent_argument",
        "invalid_agent_name",
        "unsupported_agent_kind",
        "invalid_agent_timeout",
    ] {
        let world = World::new();
        let shell = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        herdr.refuse("agent.start", code);
        let planner = world.parent("planner");
        let failed = planner.run_input(&SPAWN, "Fix it.").failed(1);
        assert_eq!(
            failed,
            format!(
                "failed: fixer was not started: herdr refused to start it ({code}). \
                 Nothing of it is kept, and its Name is free. Its tab was closed.\n"
            )
        );
        assert_nothing_kept(&world, &planner);
        assert_eq!(herdr.params("agent.start").len(), 1);
        assert_eq!(herdr.params("tab.close"), [json!({"tab_id": "w1:t7"})]);
    }
}

/// Asserts that a refused start leaves this tab open, and says so.
#[track_caller]
fn assert_left_open(world: &World, herdr: &FakeHerdr) {
    let planner = world.parent("planner");
    let failed = planner.run_input(&SPAWN, "Fix it.").failed(1);
    assert_eq!(
        failed,
        format!(
            "failed: fixer was not started: herdr refused to start it (agent_name_taken). \
             Nothing of it is kept, and its Name is free. Tab w1:t7 was not closed.\n\
             next: look at pane w1:p7 of {} before spawning again.\n",
            world.herdr_socket().display()
        )
    );
    assert_nothing_kept(world, &planner);
    assert!(!closed(herdr));
}

fn processes(shell: u32, group: u32, names: &[(u32, &str)]) -> (&'static str, Value) {
    let processes: Vec<Value> = names
        .iter()
        .map(|(pid, name)| json!({"pid": pid, "name": name}))
        .collect();
    let info = json!({"type": "pane_process_info", "process_info": {
        "pane_id": "w1:p7", "shell_pid": shell, "foreground_process_group_id": group,
        "foreground_processes": processes
    }});
    ("pane.process_info", info)
}

#[test]
fn a_tab_that_is_more_than_a_bare_shell_is_left_open() {
    let shell = Shell::at_prompt();
    let pid = shell.pid();
    let tab =
        |panes: u32| json!({"type": "tab_info", "tab": {"tab_id": "w1:t7", "pane_count": panes}});
    let pane =
        |tab: &str| json!({"type": "pane_info", "pane": {"pane_id": "w1:p7", "tab_id": tab}});
    for result in [
        ("tab.get", tab(2)),
        ("tab.get", tab(0)),
        (
            "tab.get",
            json!({"type": "tab_info", "tab": {"tab_id": "w1:t7"}}),
        ),
        // Its pane was moved away, and another is there now.
        ("pane.get", pane("w1:t8")),
        ("pane.get", json!({"type": "other"})),
        // A program that edits a line like a shell does, and one that herdr does not name.
        processes(pid, pid, &[(pid, "python3")]),
        (
            "pane.process_info",
            json!({"type": "pane_process_info", "process_info": {"pane_id": "w1:p7",
                "shell_pid": pid, "foreground_process_group_id": pid,
                "foreground_processes": [{"pid": pid}]}}),
        ),
    ] {
        let world = World::new();
        let herdr = world.herdr_with(&shell);
        let (method, result) = result;
        herdr.answer_to_if(move |request| match request["method"].as_str().unwrap() {
            "agent.start" => Some(refusal()),
            asked => (asked == method).then(|| json!({"result": result})),
        });
        assert_left_open(&world, &herdr);
    }
}

#[test]
fn a_shell_with_a_job_is_left_open() {
    let world = World::new();
    let shell = Shell::with_job();
    let herdr = world.herdr_with(&shell);
    herdr.refuse("agent.start", "agent_name_taken");
    assert_left_open(&world, &herdr);
}

#[test]
fn a_shell_that_is_no_longer_at_its_prompt_is_left_open() {
    // It shows none any more, runs something, or is another one.
    for change in 0..3 {
        let world = World::new();
        let shell = Arc::new(Shell::at_prompt());
        let other = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        let (pid, other) = (shell.pid(), other.pid());
        let started = AtomicBool::new(false);
        herdr.answer_to_if({
            let shell = Arc::clone(&shell);
            move |request| {
                let answer = match request["method"].as_str().unwrap() {
                    "agent.start" => {
                        started.store(true, Ordering::SeqCst);
                        if change == 0 {
                            shell.set(LocalModes::ICANON, true);
                        }
                        refusal()
                    }
                    "pane.process_info" if started.load(Ordering::SeqCst) => match change {
                        0 => return None,
                        1 => json!({"result": processes(pid, other, &[(other, "vi")]).1}),
                        _ => json!({"result": processes(other, other, &[(other, "zsh")]).1}),
                    },
                    _ => return None,
                };
                Some(answer)
            }
        });
        assert_left_open(&world, &herdr);
    }
}

const UNKNOWN: &str = " It is not known whether tab w1:t7 was closed.";

#[test]
fn a_tab_that_herdr_may_have_closed() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.lose("tab.close", refusal());
    let planner = world.parent("planner");
    let failed = planner.run_input(&SPAWN, "Fix it.").failed(1);
    assert!(failed.contains(&format!("{UNKNOWN}\nnext: ")), "{failed}");
    assert_nothing_kept(&world, &planner);
}

#[test]
fn a_tab_that_herdr_does_not_close() {
    let refused = |code| Some(json!({"error": {"code": code, "message": "no"}}));
    for (answer, fate) in [
        (refused("tab_close_failed"), " Tab w1:t7 was not closed."),
        (refused("internal_error"), UNKNOWN),
        (refused("unfamiliar"), UNKNOWN),
        (Some(json!({"result": {"type": "other"}})), UNKNOWN),
    ] {
        let world = World::new();
        let shell = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        herdr.answer_to_if(move |request| match request["method"].as_str().unwrap() {
            "agent.start" => Some(refusal()),
            "tab.close" => answer.clone(),
            _ => None,
        });
        let planner = world.parent("planner");
        let failed = planner.run_input(&SPAWN, "Fix it.").failed(1);
        assert!(
            failed.contains(&format!("is free.{fate}\nnext: look at pane w1:p7 ")),
            "{failed}"
        );
        assert_nothing_kept(&world, &planner);
        assert_eq!(herdr.params("tab.close").len(), 1);
    }
}

#[test]
fn a_child_that_acts_although_herdr_refuses_is_started() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    let (release, until) = mpsc::channel::<()>();
    let until = Mutex::new(until);
    herdr.answer_to_if(move |request| {
        (request["method"] == "agent.start").then(|| {
            // Fails once nothing holds it.
            let _ = until.lock().unwrap().recv();
            refusal()
        })
    });
    let planner = world.parent("planner");
    let spawning = planner.start_input(&SPAWN, "Fix it.");
    herdr.until_asked("agent.start");
    let child = world.child(&herdr);
    child.run(&["read", "c1"]).ok();
    drop(release);
    let spawned = spawning.end().ok();
    assert!(spawned.starts_with("started fixer "), "{spawned}");
    child.run_input(&["reply", "c1.1"], "Fixed.").ok();
    assert!(!closed(&herdr));
}

#[test]
fn a_pane_that_stays_busy() {
    let world = World::with_limits(brief());
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.refuse("agent.start", "agent_pane_busy");
    let planner = world.parent("planner");
    let failed = planner.run_input(&SPAWN, "Fix it.").failed(1);
    assert!(
        failed.contains(" Tab w1:t7 was not closed.\nnext: "),
        "{failed}"
    );
    assert_nothing_kept(&world, &planner);
    assert!(!closed(&herdr));
}

#[test]
fn a_retry_is_told_the_same_and_starts_nothing() {
    for restarts in [false, true] {
        let mut world = World::new();
        let shell = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        herdr.refuse("agent.start", "agent_name_taken");
        let planner = world.parent("planner");
        let socket = world.root().join("proxy.sock");
        let gone = world.root().join("gone.sock");
        // The answer to the first attempt is lost, and the second reaches no daemon.
        let daemon = world.socket();
        let reached = Arc::new(AtomicBool::new(!restarts));
        let proxy = Proxy::route(&socket, 1, {
            let reached = Arc::clone(&reached);
            move |before| {
                if before == 0 || reached.load(Ordering::SeqCst) {
                    daemon.clone()
                } else {
                    gone.clone()
                }
            }
        });
        let spawning = planner
            .clone()
            .env("BROKER_SOCKET", &socket)
            .start_input(&SPAWN, "Fix it.");
        herdr.until_asked("tab.close");
        if restarts {
            while proxy.requests() < 2 {
                std::thread::yield_now();
            }
            world.stop();
            herdr.recover();
            world.start(Limits::default());
            reached.store(true, Ordering::SeqCst);
        }
        let failed = spawning.end().failed(1);
        assert!(
            failed.starts_with("failed: fixer was not started: herdr refused to start it "),
            "{failed}"
        );
        let asked = ["tab.create", "agent.start", "tab.close"];
        assert_eq!(asked.map(|method| herdr.params(method).len()), [1, 1, 1]);
        assert_nothing_kept(&world, &planner);
    }
}
