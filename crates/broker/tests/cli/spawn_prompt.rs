//! Waiting for the shell of a new pane to be at its prompt.
use crate::support::{FakeHerdr, Shell, World};
use forge_broker::Limits;
use rustix::termios::LocalModes;
use serde_json::{Value, json};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

/// One whose daemon gives a shell little time.
fn impatient() -> World {
    World::with_limits(Limits {
        spawn: Duration::from_millis(300),
        ..Limits::default()
    })
}

#[track_caller]
fn assert_never_started(world: &World, herdr: &FakeHerdr) {
    let planner = world.parent("planner");
    let spawn = ["spawn", "claude", "--name", "fixer"];
    let failed = planner.run_input(&spawn, "Fix it.").failed(1);
    assert_eq!(
        failed,
        format!(
            "failed: fixer was not started: its shell never was at a prompt. \
             Nothing of it is kept, and its Name is free. Tab w1:t7 was not closed.\n\
             next: look at pane w1:p7 of {} before spawning again.\n",
            world.herdr_socket().display()
        )
    );
    world.person().run(&["agents", "fixer"]).failed(1);
    assert_eq!(herdr.params("tab.create").len(), 1);
    assert!(herdr.params("agent.start").is_empty());
    assert!(!herdr.methods().contains(&"tab.close".to_owned()));
}

#[test]
fn the_agent_is_started_once_the_shell_is_at_its_prompt() {
    let world = World::new();
    let shell = Arc::new(Shell::starting());
    let herdr = world.herdr_with(&shell);
    let polls = Arc::new(AtomicUsize::new(0));
    herdr.before_answering({
        let (shell, polls) = (Arc::clone(&shell), Arc::clone(&polls));
        move |request| match request["method"].as_str().unwrap() {
            // Nothing but its terminal's mode shows that the startup file has ended.
            "pane.process_info" if polls.fetch_add(1, Ordering::SeqCst) == 3 => shell.show_prompt(),
            "agent.start" => assert!(polls.load(Ordering::SeqCst) >= 5),
            _ => {}
        }
    });
    let planner = world.parent("planner");
    planner.run_input(&["spawn", "claude"], "Fix it.").ok();
    assert_eq!(polls.load(Ordering::SeqCst), 5);
    assert_eq!(
        herdr.params("pane.process_info"),
        vec![json!({"pane_id": "w1:p7"}); 5]
    );
}

#[test]
fn two_polls_must_agree() {
    let world = World::new();
    let shell = Arc::new(Shell::starting());
    let herdr = world.herdr_with(&shell);
    let polls = Arc::new(AtomicUsize::new(0));
    herdr.before_answering({
        let (shell, polls) = (Arc::clone(&shell), Arc::clone(&polls));
        move |request| {
            if request["method"] == "pane.process_info" {
                let before = polls.fetch_add(1, Ordering::SeqCst);
                // Once only, then not for a while.
                shell.set(
                    LocalModes::ICANON | LocalModes::ECHO,
                    !matches!(before, 1 | 4..),
                );
            }
        }
    });
    let planner = world.parent("planner");
    planner.run_input(&["spawn", "claude"], "Fix it.").ok();
    assert_eq!(polls.load(Ordering::SeqCst), 6);
}

#[test]
fn a_shell_in_its_startup_file_is_at_no_prompt() {
    let world = impatient();
    let shell = Shell::starting();
    let herdr = world.herdr_with(&shell);
    assert_never_started(&world, &herdr);
    assert_eq!(Limits::default().spawn, Duration::from_secs(30));
    assert_eq!(Limits::default().prompt, Duration::from_millis(50));
}

#[test]
fn both_modes_must_be_off() {
    for mode in [LocalModes::ICANON, LocalModes::ECHO] {
        let world = impatient();
        let shell = Shell::at_prompt();
        shell.set(mode, true);
        let herdr = world.herdr_with(&shell);
        assert_never_started(&world, &herdr);
    }
}

#[test]
fn only_the_shell_may_be_in_the_foreground() {
    let shell = Shell::at_prompt();
    let other = Shell::at_prompt();
    let (pid, other) = (shell.pid(), other.pid());
    let process = |pid: u32| json!({"pid": pid, "name": "zsh", "cmdline": "zsh"});
    let cases: [(Value, Value, Value); 8] = [
        (json!(pid), json!(other), json!([process(other)])),
        (json!(pid), json!(other), json!([process(pid)])),
        (
            json!(pid),
            json!(pid),
            json!([process(pid), process(other)]),
        ),
        (json!(pid), json!(pid), json!([process(other)])),
        (json!(pid), json!(pid), json!([])),
        (json!(null), json!(null), json!([])),
        (json!(null), json!(null), json!([process(pid)])),
        (json!(pid), json!(null), json!([process(pid)])),
    ];
    for (shell_pid, group, processes) in cases {
        let world = impatient();
        let herdr = world.herdr_with(&shell);
        let result = json!({"type": "pane_process_info", "process_info": {
            "pane_id": "w1:p7", "shell_pid": shell_pid,
            "foreground_process_group_id": group, "foreground_processes": processes
        }});
        herdr.answer_to("pane.process_info", json!({"result": result}));
        assert_never_started(&world, &herdr);
    }
}

#[test]
fn a_shell_without_a_terminal_or_that_is_gone_is_at_no_prompt() {
    let world = impatient();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    // The process lives on as a name only until it is dropped.
    drop(shell);
    assert_never_started(&world, &herdr);

    let world = impatient();
    let herdr = world.herdr();
    let mut plain = std::process::Command::new("sleep")
        .arg("600")
        .stdin(std::process::Stdio::null())
        .spawn()
        .unwrap();
    herdr.shell_process(plain.id());
    assert_never_started(&world, &herdr);
    plain.kill().unwrap();
    plain.wait().unwrap();
}

#[test]
fn a_herdr_that_cannot_tell_leaves_it_at_no_prompt() {
    let world = impatient();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.answer_to(
        "pane.process_info",
        json!({"error": {"code": "pane_not_found", "message": "no"}}),
    );
    assert_never_started(&world, &herdr);
}

#[test]
fn a_pane_that_is_busy_again_is_tried_again() {
    let world = World::new();
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.refuse_once("agent.start", "agent_pane_busy");
    let planner = world.parent("planner");
    planner.run_input(&["spawn", "claude"], "Fix it.").ok();
    let methods = herdr.methods();
    let after = methods
        .iter()
        .skip_while(|method| *method != "tab.create")
        .take(8)
        .collect::<Vec<_>>();
    let poll = "pane.process_info";
    assert_eq!(
        after,
        [
            "tab.create",
            poll,
            poll,
            "agent.start",
            poll,
            poll,
            "agent.start",
            "agent.list"
        ]
    );
}
