//! What makes a Spawn uncertain, and that everything of it is kept.
use crate::support::{Caller, FakeHerdr, Shell, World};
use forge_broker::Limits;
use serde_json::json;
use std::time::{Duration, Instant};

const SPAWN: [&str; 4] = ["spawn", "claude", "--name", "fixer"];

/// A Spawn of `fixer` from a shell that is at its prompt.
struct Uncertain {
    world: World,
    _shell: Shell,
    herdr: FakeHerdr,
    planner: Caller,
}

impl Uncertain {
    fn new(limits: Limits) -> Self {
        let world = World::with_limits(limits);
        let shell = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        let planner = world.parent("planner");
        Self {
            world,
            _shell: shell,
            herdr,
            planner,
        }
    }

    /// Asserts that it is uncertain for this reason, long before its time is over.
    #[track_caller]
    fn at_once(&self, why: &str) {
        let began = Instant::now();
        self.eventually(why);
        assert!(began.elapsed() < Limits::default().spawn / 2);
    }

    /// Asserts that it is uncertain for this reason, and that nothing was removed or done twice.
    #[track_caller]
    fn eventually(&self, why: &str) {
        let uncertain = self.planner.run_input(&SPAWN, "Fix it.").failed(7);
        let expected = format!(
            "uncertain: fixer (claude, account ~/.claude) in {} may be running, but {why}. \
             Its Instructions are c1.1.\nnext: look ",
            self.world.work()
        );
        assert!(uncertain.starts_with(&expected), "{uncertain}");
        let shown = self.world.person().run(&["agents", "fixer"]).ok();
        assert!(shown.contains(": uncertain at "), "{shown}");
        assert!(shown.contains(&format!(", {why}\n")), "{shown}");
        self.planner.send("fixer", "Are you there?");
        let taken = self.planner.run_input(&SPAWN, "Fix it.").failed(1);
        assert!(taken.starts_with("refused: fixer is taken"), "{taken}");
        assert_eq!(self.herdr.params("tab.create").len(), 1);
        assert!(self.herdr.params("agent.start").len() <= 1);
        assert!(!self.herdr.methods().contains(&"tab.close".to_owned()));
    }
}

const LOST: &str = "an answer of herdr was lost";

#[test]
fn a_lost_answer() {
    for method in ["tab.create", "agent.start"] {
        let spawn = Uncertain::new(Limits::default());
        spawn.herdr.hang_up_on(method);
        spawn.at_once(LOST);
    }
}

#[test]
fn an_answer_that_does_not_come() {
    for method in ["tab.create", "agent.start"] {
        let spawn = Uncertain::new(Limits {
            spawn: Duration::from_millis(400),
            ..Limits::default()
        });
        spawn.herdr.leave_unanswered(method);
        spawn.eventually(LOST);
    }
}

#[test]
fn an_answer_that_cannot_be_read() {
    for method in ["tab.create", "agent.start"] {
        let spawn = Uncertain::new(Limits::default());
        spawn
            .herdr
            .answer_to(method, json!({"result": {"type": "other"}}));
        spawn.at_once(LOST);
    }
}

#[test]
fn a_tab_that_herdr_may_have_opened_before_it_failed() {
    for code in [
        "server_unavailable",
        "internal_error",
        "timeout",
        "tab_create_failed",
        "unfamiliar",
    ] {
        let spawn = Uncertain::new(Limits::default());
        spawn.herdr.refuse("tab.create", code);
        spawn.at_once("herdr's refusal does not say that nothing was started");
    }
}

#[test]
fn a_refused_start_that_does_not_say_that_nothing_was_started() {
    // The first is also the error of one step after the command was typed.
    for code in [
        "agent_pane_unavailable",
        "agent_start_input_failed",
        "server_unavailable",
        "unfamiliar",
    ] {
        let spawn = Uncertain::new(Limits::default());
        spawn.herdr.refuse("agent.start", code);
        spawn.at_once("herdr's refusal does not say that nothing was started");
    }
}

#[test]
fn an_agent_that_is_blocked() {
    let spawn = Uncertain::new(Limits::default());
    spawn.herdr.start_nothing();
    spawn.herdr.started_is("blocked");
    spawn.at_once("herdr says that it is blocked, so it is probably at a dialog");
    let session = spawn.herdr.chosen_session();
    assert_eq!(
        spawn.herdr.params("agent.get"),
        [json!({"target": format!("broker-{}", &session[..8])})]
    );
}

#[test]
fn an_agent_that_disappeared() {
    // As it does with its tab.
    let spawn = Uncertain::new(Limits::default());
    spawn.herdr.start_nothing();
    spawn.herdr.refuse("agent.get", "agent_not_found");
    spawn.at_once("its tab or agent disappeared");
}

#[test]
fn an_idle_agent_without_the_chosen_session() {
    let limits = Limits {
        spawn: Duration::from_secs(2),
        ..Limits::default()
    };
    let spawn = Uncertain::new(limits);
    spawn.herdr.start_nothing();
    spawn.herdr.started_is("idle");
    let began = Instant::now();
    spawn.eventually("it is idle without the chosen Session, so it is probably at a dialog");
    // Until then it may yet show.
    assert!(began.elapsed() + limits.look > limits.spawn);
}

#[test]
fn an_agent_of_which_herdr_does_not_tell() {
    let spawn = Uncertain::new(Limits {
        spawn: Duration::from_secs(2),
        ..Limits::default()
    });
    spawn.herdr.start_nothing();
    spawn.herdr.refuse("agent.get", "server_unavailable");
    spawn.eventually("its Session was not seen");
    assert!(spawn.herdr.params("agent.get").len() > 1);
}

#[test]
fn a_blocked_agent_with_the_chosen_session_is_started() {
    let spawn = Uncertain::new(Limits::default());
    spawn.herdr.start_nothing();
    // It shows between the two things that herdr is asked.
    spawn.herdr.start_once_asked("agent.get", "blocked");
    let started = spawn.planner.run_input(&SPAWN, "Fix it.").ok();
    assert!(started.starts_with("started fixer "), "{started}");
}
