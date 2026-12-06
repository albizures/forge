//! A database that fails while an Agent is being spawned.
use crate::support::{Caller, FakeHerdr, Shell, World, brief};
use forge_broker::Limits;
use rusqlite::Connection;
use serde_json::{Value, json};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    time::Duration,
};

const REPLACE: [&str; 5] = ["spawn", "claude", "--name", "fixer", "--replace"];

/// A Spawn that is to replace `fixer`.
struct Failing {
    world: World,
    herdr: FakeHerdr,
    planner: Caller,
    old: Caller,
    /// Holds the database's lock once it is taken.
    lock: Arc<Mutex<Option<Connection>>>,
    _shell: Shell,
}

impl Failing {
    fn new() -> Self {
        let world = World::with_limits(Limits {
            database: Duration::from_millis(50),
            ..brief()
        });
        let shell = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        let planner = world.parent("planner");
        let old = world.agent("fixer");
        Self {
            world,
            herdr,
            planner,
            old,
            lock: Arc::default(),
            _shell: shell,
        }
    }

    /// Has the database locked from when herdr is asked for this, to which this is the answer.
    fn lock_at(&self, asked: &'static str, answer: Option<Value>) {
        let lock = Arc::clone(&self.lock);
        let database = self.database();
        self.herdr.answer_to_if(move |request| {
            if request["method"] != asked {
                return None;
            }
            let mut lock = lock.lock().unwrap();
            if lock.is_none() {
                let connection = Connection::open(&database).unwrap();
                connection.busy_timeout(Duration::from_secs(10)).unwrap();
                connection.execute_batch("BEGIN EXCLUSIVE").unwrap();
                *lock = Some(connection);
            }
            answer.clone()
        });
    }

    fn unlock(&self) {
        self.lock.lock().unwrap().take().expect("a lock");
    }

    fn database(&self) -> PathBuf {
        self.world.daemon_directory().join("broker.sqlite3")
    }

    /// Asserts that the old Agent has its Name, and that nothing is left of the Child.
    #[track_caller]
    fn assert_kept(&self) {
        let same = self.old.run(&["register", "--name", "fixer"]).ok();
        assert_eq!(same, "registered as fixer (already)\n");
        let listed = self.world.person().run(&["agents", "--retired"]).ok();
        assert_eq!(listed.matches("\nfixer ").count(), 1, "{listed}");
        assert_eq!(self.planner.send("fixer", "To the old one"), "c2.1");
        // The Name is spoken for no more.
        self.herdr.recover();
        self.planner.run_input(&REPLACE, "Fix it.").ok();
    }
}

#[test]
fn a_tab_that_could_not_be_recorded_fails_the_spawn() {
    let failing = Failing::new();
    failing.lock_at("tab.create", None);
    let failed = failing.planner.run_input(&REPLACE, "Fix it.").failed(1);
    assert_eq!(
        failed,
        format!(
            "failed: fixer was not started: the daemon could not store its tab. \
             Nothing of it is kept, and the Agent called fixer stays. Tab w1:t7 was not closed.\n\
             next: look at pane w1:p7 of {} before spawning again.\n",
            failing.world.herdr_socket().display()
        )
    );
    assert!(failing.herdr.params("agent.start").is_empty());
    failing.unlock();
    failing.assert_kept();
}

#[test]
fn a_refused_start_fails_the_spawn_although_it_cannot_be_stored() {
    let failing = Failing::new();
    let refusal = json!({"error": {"code": "agent_name_taken", "message": "no"}});
    failing.lock_at("agent.start", Some(refusal));
    let failed = failing.planner.run_input(&REPLACE, "Fix it.").failed(1);
    assert!(
        failed.starts_with("failed: fixer was not started: herdr refused to start it ")
            && failed.contains(" Tab w1:t7 was not closed.\nnext: "),
        "{failed}"
    );
    // Whether a Child has acted cannot be told, so its tab stays.
    assert!(failing.herdr.params("tab.close").is_empty());
    failing.unlock();
    failing.assert_kept();
}

#[test]
fn an_accepted_start_that_cannot_be_stored_is_unknown_and_not_hidden_for_long() {
    let failing = Failing::new();
    failing.herdr.start_nothing();
    failing.lock_at("agent.start", None);
    let unknown = failing.planner.run_input(&REPLACE, "Fix it.").failed(7);
    let check = unknown
        .strip_prefix(
            "unknown: the daemon could not store what became of fixer, which may be running.\n\
             next: forge-broker agents ",
        )
        .unwrap_or_else(|| panic!("{unknown}"));
    let id = check.split(';').next().unwrap().to_owned();
    failing.unlock();
    let shown = failing.world.person().run(&["agents", &id]).ok();
    assert!(
        shown.contains(": uncertain at ") && shown.contains(", its Session was not seen\n"),
        "{shown}"
    );
    let shown = failing.world.person().run(&["agents", "fixer"]).ok();
    assert!(shown.contains("\nspawned by planner "), "{shown}");
    // It is hidden no more, and has the Name.
    failing.planner.send("fixer", "To the new one");
    let gone = failing.old.run(&["inbox"]).failed(5);
    assert!(gone.starts_with("not registered: "), "{gone}");
}

#[test]
fn a_database_that_recovers_in_time_loses_nothing() {
    let failing = Failing::new();
    failing.lock_at("agent.start", None);
    let spawning = failing.planner.start_input(&REPLACE, "Fix it.");
    // The daemon has failed to store that the start was accepted once it goes on looking.
    failing.herdr.until_asked("agent.get");
    failing.unlock();
    let spawned = spawning.end().ok();
    assert!(spawned.starts_with("started fixer "), "{spawned}");
}
