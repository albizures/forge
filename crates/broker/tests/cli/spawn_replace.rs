//! Spawning an Agent under a Name that is taken.
use crate::support::{Caller, FakeHerdr, Shell, Started, World, brief, herdr::claude};
use forge_broker::Limits;

const REPLACE: [&str; 5] = ["spawn", "claude", "--name", "fixer", "--replace"];

/// A World with an Agent called `fixer` that has unread mail.
struct Taken {
    world: World,
    shell: Shell,
    herdr: FakeHerdr,
    planner: Caller,
    old: Caller,
}

impl Taken {
    fn new(limits: Limits, shell: Shell) -> Self {
        let world = World::with_limits(limits);
        let herdr = world.herdr_with(&shell);
        let planner = world.parent("planner");
        let old = world.agent("fixer");
        planner.send("fixer", "To the old one");
        Self {
            world,
            shell,
            herdr,
            planner,
            old,
        }
    }

    fn spawn(&self) -> Started {
        self.planner.start_input(&REPLACE, "Fix it.")
    }

    /// Asserts that the old Agent keeps its Name, Inbox and Session.
    #[track_caller]
    fn assert_kept(&self) {
        let same = self.old.run(&["register", "--name", "fixer"]).ok();
        assert!(same.contains("fixer"), "{same}");
        let shown = self
            .world
            .person()
            .run(&["agents", "fixer", "--retired"])
            .ok();
        let agents = shown
            .lines()
            .filter(|line| line.starts_with("fixer "))
            .count();
        assert_eq!(agents, 1, "{shown}");
        assert!(!shown.contains("spawned by"), "{shown}");
        let inbox = self.old.run(&["inbox"]).ok();
        assert!(inbox.contains("c1"), "{inbox}");
        self.planner.send("fixer", "More for the old one");
        let read = self.old.run(&["read", "c1"]).ok();
        assert!(read.contains("To the old one"), "{read}");
    }

    /// Asserts that the Child has the Name, and that the old Agent is Retired.
    #[track_caller]
    fn assert_replaced(&self) {
        let gone = self.old.run(&["inbox"]).failed(5);
        assert!(gone.starts_with("not registered: "), "{gone}");
        let refused = self.planner.run_input(&["send", "c1"], "Hello").failed(1);
        assert!(refused.starts_with("recipient retired: "), "{refused}");
        let shown = self.world.person().run(&["agents", "fixer"]).ok();
        let agents = shown
            .lines()
            .filter(|line| line.starts_with("fixer "))
            .count();
        assert_eq!(agents, 1, "{shown}");
        assert!(shown.contains("\nspawned by planner "), "{shown}");
        let sent = self
            .planner
            .run_input(&["send", "fixer"], "To the new one")
            .ok();
        assert!(sent.contains("c2"), "{sent}");
        // Its history stays readable.
        let history = self
            .world
            .person()
            .run(&["agents", "fixer", "--retired"])
            .ok();
        assert!(history.contains(" retired "), "{history}");
        let read = self
            .world
            .person()
            .run(&["read", "c1.1", "--operator"])
            .ok();
        assert!(read.contains("To the old one"), "{read}");
    }
}

#[test]
fn a_child_that_starts_replaces_the_agent() {
    let taken = Taken::new(Limits::default(), Shell::at_prompt());
    let spawned = taken.spawn().end().ok();
    assert!(spawned.starts_with("started fixer "), "{spawned}");
    taken.assert_replaced();
    let child = taken.world.child(&taken.herdr);
    let read = child.run(&["read", "c2"]).ok();
    assert!(read.contains("\n  Fix it.\n"), "{read}");
}

#[test]
fn the_name_must_be_given_and_taken() {
    let taken = Taken::new(Limits::default(), Shell::at_prompt());
    let usage = ["spawn", "claude", "--replace"];
    let usage = taken.planner.run_input(&usage, "Fix it.").failed(2);
    assert!(usage.starts_with("usage: "), "{usage}");
    let free = ["spawn", "claude", "--name", "nobody", "--replace"];
    assert_eq!(
        taken.planner.run_input(&free, "Fix it.").failed(1),
        "refused: nobody is called nobody. To use that Name, spawn without --replace.\n"
    );
    assert!(taken.herdr.params("tab.create").is_empty());
    let read = taken.world.person().run(&["read", "c2", "--operator"]);
    assert_eq!(read.failed(1), "refused: no Conversation c2.\n");
}

#[test]
fn an_agent_does_not_replace_itself() {
    let taken = Taken::new(Limits::default(), Shell::at_prompt());
    let own = ["spawn", "claude", "--name", "planner", "--replace"];
    let refused = taken.planner.run_input(&own, "Fix it.").failed(1);
    assert!(refused.starts_with("refused: you are planner"), "{refused}");
    assert!(taken.herdr.params("tab.create").is_empty());
    taken.planner.run(&["inbox"]).ok();
}

#[test]
fn a_refused_spawn_leaves_the_agent_as_it_was() {
    let taken = Taken::new(Limits::default(), Shell::at_prompt());
    taken.herdr.speak(23);
    let refused = taken.spawn().end().failed(1);
    assert!(refused.starts_with("refused: "), "{refused}");
    taken.assert_kept();
}

#[test]
fn a_failed_spawn_leaves_the_agent_as_it_was() {
    let taken = Taken::new(Limits::default(), Shell::at_prompt());
    taken.herdr.refuse("agent.start", "agent_name_taken");
    assert_eq!(
        taken.spawn().end().failed(1),
        "failed: fixer was not started: herdr refused to start it (agent_name_taken). \
         Nothing of it is kept, and the Agent called fixer stays. Its tab was closed.\n"
    );
    taken.assert_kept();
    // It may be tried again.
    taken.herdr.recover();
    taken.spawn().end().ok();
}

#[test]
fn until_the_child_shows_the_agent_stays() {
    let taken = Taken::new(Limits::default(), Shell::starting());
    let spawning = taken.spawn();
    taken.herdr.until_asked("pane.process_info");
    // It may still change its Session, as it does after /clear.
    for session in [&taken.world.claude("cleared"), &taken.old] {
        session.run(&["register", "--continue", "fixer"]).ok();
    }
    taken.assert_kept();
    // The Name is spoken for.
    let refused = "refused: fixer is being spawned, and cannot be used yet.\n";
    let other = taken.world.parent("other");
    let again = other.run_input(&REPLACE, "Fix it too.").failed(1);
    assert_eq!(again, refused);
    let take = ["register", "--replace", "fixer"];
    assert_eq!(other.run(&take).failed(1), refused);
    let retire = ["retire", "fixer", "--operator"];
    assert_eq!(taken.world.person().run(&retire).failed(1), refused);
    taken.shell.show_prompt();
    spawning.end().ok();
    taken.assert_replaced();
}

#[test]
fn it_is_retired_once_herdr_accepts_the_start() {
    let taken = Taken::new(Limits::default(), Shell::starting());
    taken.herdr.start_nothing();
    let spawning = taken.spawn();
    taken.herdr.until_asked("pane.process_info");
    let asked = taken.herdr.methods().len();
    taken.shell.show_prompt();
    taken.herdr.until_asked_after("agent.list", asked);
    taken.assert_replaced();
    let session = taken.herdr.chosen_session();
    taken.herdr.list([claude(&session, "w1:p7", "working")]);
    spawning.end().ok();
}

#[test]
fn it_is_retired_once_the_child_acts() {
    let taken = Taken::new(Limits::default(), Shell::at_prompt());
    let held = taken.herdr.hold("agent.start");
    let spawning = taken.spawn();
    taken.herdr.until_asked("agent.start");
    let child = taken.world.child(&taken.herdr);
    // Even by a command that is refused.
    child.run(&["read", "c9"]).failed(1);
    taken.assert_replaced();
    drop(held);
    spawning.end().ok();
}

#[test]
fn it_is_retired_if_the_spawn_is_uncertain() {
    let taken = Taken::new(Limits::default(), Shell::at_prompt());
    taken.herdr.hang_up_on("agent.start");
    taken.spawn().end().failed(7);
    taken.assert_replaced();
}

#[test]
fn it_is_retired_if_the_daemon_stops_midway() {
    let mut taken = Taken::new(Limits::default(), Shell::starting());
    let spawning = taken.spawn();
    taken.herdr.until_asked("pane.process_info");
    taken.world.stop();
    // A request sent just before the stop may still be on its way into the record.
    let before = taken.herdr.settled_requests();
    taken.world.start(Limits::default());
    spawning.end().failed(7);
    assert_eq!(taken.herdr.requests(), before);
    taken.assert_replaced();
}

#[test]
fn a_child_of_an_older_spawn_that_comes_alive_is_unregistered() {
    let world = World::with_limits(brief());
    let shell = Shell::at_prompt();
    let herdr = world.herdr_with(&shell);
    herdr.hang_up_on("agent.start");
    let planner = world.parent("planner");
    let spawn = ["spawn", "claude", "--name", "fixer"];
    planner.run_input(&spawn, "Fix it.").failed(7);
    let older = world.child(&herdr);
    let session = herdr.chosen_session();
    herdr.recover();
    planner.run_input(&REPLACE, "Fix it.").ok();
    herdr.list([
        claude(&session, "w1:p7", "working"),
        claude(&herdr.chosen_session(), "w1:p7", "working"),
    ]);
    for command in [&["read", "c1"][..], &["inbox"], &["read", "c2"]] {
        let refused = older.run(command).failed(5);
        assert!(refused.starts_with("not registered: "), "{refused}");
    }
    world.child(&herdr).run(&["read", "c2"]).ok();
    world.assert_state("fixer", "in herdr");
}

#[test]
fn a_retry_replaces_once() {
    let taken = Taken::new(Limits::default(), Shell::at_prompt());
    let socket = taken.world.side_socket("proxy");
    let _proxy = crate::support::Proxy::start(&socket, &taken.world.socket(), 1);
    let spawner = taken.planner.clone().through(&socket);
    spawner.run_input(&REPLACE, "Fix it.").ok();
    taken.assert_replaced();
    assert_eq!(taken.herdr.params("agent.start").len(), 1);
}
