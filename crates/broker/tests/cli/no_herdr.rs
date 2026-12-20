//! broker knows nothing of herdr: a Participant in a herdr pane is a Participant like any other, and no
//! command asks herdr anything.
use crate::support::{Caller, World};
use std::{os::unix::net::UnixListener, path::PathBuf};

/// A socket where herdr would listen, which tells whether anything connected to it.
struct Herdr {
    listener: UnixListener,
    socket: PathBuf,
    _directory: tempfile::TempDir,
}

impl Herdr {
    fn listening() -> Self {
        let directory = tempfile::tempdir().unwrap();
        let socket = directory.path().join("herdr.sock");
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        Self {
            listener,
            socket,
            _directory: directory,
        }
    }

    /// The caller in a pane of this herdr.
    fn pane(&self, caller: Caller) -> Caller {
        caller
            .env("HERDR_SOCKET_PATH", &self.socket)
            .env("HERDR_PANE_ID", "w9:p9")
    }

    /// A Claude Session in a pane of this herdr, registered under this Name.
    #[track_caller]
    fn participant(&self, world: &World, name: &str) -> Caller {
        let participant = self.pane(world.claude(&format!("session-of-{name}")));
        participant.run(&["register", "--name", name]).ok();
        participant
    }

    #[track_caller]
    fn assert_unasked(&self) {
        match self.listener.accept() {
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {}
            other => panic!("herdr was asked: {other:?}"),
        }
    }
}

/// Hides the time in `(last seen 14:02)`, which may have a date before it.
fn timeless(output: &str) -> String {
    let (before, after) = output.split_once("(last seen ").unwrap();
    let (time, after) = after.split_once(')').unwrap();
    assert!(time.contains(':'), "{output}");
    format!("{before}(last seen TIME){after}")
}

#[test]
fn a_recipient_in_herdr_is_waited_for_until_the_timeout() {
    let world = World::new();
    let herdr = Herdr::listening();
    herdr.participant(&world, "reviewer");
    let planner = herdr.participant(&world, "planner");
    planner.request("reviewer", "Review it.");
    let ran = planner.run(&["wait", "c1.1", "--timeout", "1s"]);
    assert_eq!((ran.code, ran.stderr.as_str()), (3, ""), "{ran:?}");
    let (before, after) = ran.stdout.split_once(" last seen at ").unwrap();
    let (time, after) = after.split_once(".\n").unwrap();
    assert!(time.contains(':'), "{ran:?}");
    assert_eq!(
        format!("{before} last seen at TIME.\n{after}"),
        "timeout: nothing after 1s. Nothing is settled; it is safe to wait again.\n\
         c1.1: reviewer was last seen at TIME.\n\
         next: tell your user, or wait again: forge-broker wait c1.1 --timeout 1s (run in the background)\n"
    );
    assert!(!ran.stdout.contains("herdr"), "{ran:?}");
    herdr.assert_unasked();
}

#[test]
fn participants_lists_a_participant_in_herdr_like_any_other() {
    let world = World::new();
    let herdr = Herdr::listening();
    herdr.participant(&world, "reviewer");
    let listed = world.person().run(&["participants"]).ok();
    let rows: Vec<Vec<&str>> = listed
        .lines()
        .map(|line| line.split_whitespace().collect())
        .collect();
    assert_eq!(
        rows[0],
        [
            "NAME",
            "VENDOR",
            "SEEN",
            "SESSION",
            "WAITING",
            "NOTICES",
            "DIRECTORY"
        ]
    );
    assert_eq!(rows[1][..2], ["reviewer", "claude"]);
    assert_eq!(rows[1][3..6], ["yes", "no", "no"]);
    let one = world.person().run(&["participants", "reviewer"]).ok();
    assert!(!one.contains("herdr"), "{one}");
    herdr.assert_unasked();
}

#[test]
fn a_session_that_lost_its_name_is_told_only_when_it_was_last_seen() {
    let world = World::new();
    let herdr = Herdr::listening();
    herdr.participant(&world, "planner");
    let continued = herdr
        .pane(world.claude("s2"))
        .run(&["register", "--continue", "planner"])
        .ok();
    assert_eq!(
        timeless(&continued),
        "registered as planner, continuing it\n\
         Session session-of-planner is displaced (last seen TIME)\n\
         next: forge-broker inbox\n"
    );
    herdr.assert_unasked();
}
