//! Where herdr shows an Agent's Session.
use crate::support::{
    FakeHerdr, World,
    herdr::{claude, pi, unidentified},
};

#[track_caller]
fn assert_shown(world: &World, name: &str, state: &str, route: &str) {
    assert_eq!(world.state(name), (state.to_owned(), route.to_owned()));
}

#[test]
fn it_is_found_by_vendor_and_session_id() {
    let world = World::new();
    let herdr = world.herdr();
    let (one, two) = (world.claude("s1"), world.pi("s2"));
    for (caller, name) in [(one, "one"), (two, "two")] {
        let caller = caller.in_herdr(&world.herdr_socket());
        caller.run(&["register", "--name", name]).ok();
    }
    assert_eq!(herdr.methods(), ["agent.list", "agent.list"]);
    // Neither the pane its shell says it is in, nor a session of the other vendor, nor part of an ID.
    herdr.list([
        claude("s2", "w1:p1", "idle"),
        pi("s1", "w1:p2", "idle"),
        pi("ss2", "w1:p3", "idle"),
        claude("s11", "w1:p4", "idle"),
        unidentified("w9:p9", "idle"),
    ]);
    assert_shown(&world, "one", "unknown", "-");
    assert_shown(&world, "two", "unknown", "-");
    herdr.list([claude("s1", "w1:p5", "idle"), pi("s2", "w2:p6", "blocked")]);
    assert_shown(&world, "one", "in herdr", "w1:p5");
    assert_shown(&world, "two", "in herdr", "w2:p6");
    // Looked up again whenever it is used.
    herdr.list([claude("s1", "w1:p7", "idle"), pi("s2", "w2:p6", "idle")]);
    assert_shown(&world, "one", "in herdr", "w1:p7");
    let listed = world.person().run(&["agents", "one"]).ok();
    let last = format!(
        ", in pane w1:p7 of {}\n\nSessions of one, the latest first\n",
        world.herdr_socket().display()
    );
    assert!(listed.contains("\n\nlast seen in herdr at "), "{listed}");
    assert!(listed.contains(&last), "{listed}");
}

#[test]
fn several_panes_are_no_usable_route() {
    let world = World::new();
    let herdr = world.herdr();
    world.agent_in_herdr("one");
    let session = "session-of-one";
    herdr.list([
        claude(session, "w1:p1", "idle"),
        claude(session, "w1:p2", "idle"),
    ]);
    assert_shown(&world, "one", "in herdr", "-");
}

#[test]
fn one_lookup_answers_for_every_agent_in_the_same_herdr() {
    let world = World::new();
    let herdr = world.herdr();
    let other_socket = world.root().join("other.sock");
    let other = FakeHerdr::new(&other_socket);
    world.agent_in_herdr("one");
    world.agent_in_herdr("two");
    let three = world.claude("s3").in_herdr(&other_socket);
    three.run(&["register", "--name", "three"]).ok();
    herdr.list([
        claude("session-of-one", "w1:p1", "idle"),
        claude("session-of-two", "w1:p2", "idle"),
        claude("s3", "w1:p3", "idle"),
    ]);
    let before = (herdr.requests(), other.requests());
    assert_eq!(before, (2, 1));
    let listed = world.person().run(&["agents"]).ok();
    assert_eq!(listed.matches("  in herdr").count(), 2, "{listed}");
    assert_eq!((herdr.requests(), other.requests()), (3, 2));
    // Only the herdr that a Session says it is in is asked for it.
    assert_shown(&world, "three", "unknown", "-");
    world.person().run(&["agents", "three"]).ok();
    assert_eq!((herdr.requests(), other.requests()), (4, 4));
}

#[test]
fn register_works_outside_herdr() {
    let world = World::new();
    let herdr = world.herdr();
    herdr.list([claude("session-of-one", "w1:p1", "idle")]);
    world.agent("one");
    // A pane alone is none, and nor is a path that depends on where the daemon runs.
    let in_pane = world.claude("s2").env("HERDR_PANE_ID", "w1:p1");
    in_pane.run(&["register", "--name", "two"]).ok();
    let relative = world.claude("s3").env("HERDR_SOCKET_PATH", "herdr.sock");
    relative.run(&["register", "--name", "three"]).ok();
    for name in ["one", "two", "three"] {
        assert_shown(&world, name, "unknown", "-");
    }
    assert_eq!(herdr.requests(), 0);
}

#[test]
fn a_session_that_says_it_is_in_another_herdr_is_sought_there() {
    let world = World::new();
    let herdr = world.herdr();
    let other_socket = world.root().join("other.sock");
    let other = FakeHerdr::new(&other_socket);
    let session = "session-of-one";
    herdr.list([claude(session, "w1:p1", "idle")]);
    other.list([claude(session, "w2:p2", "idle")]);
    let one = world.agent_in_herdr("one");
    assert_shown(&world, "one", "in herdr", "w1:p1");
    one.clone().in_herdr(&other_socket).run(&["inbox"]).ok();
    assert_shown(&world, "one", "in herdr", "w2:p2");
    // A command that says nothing leaves it where it was.
    world.claude(session).run(&["inbox"]).ok();
    assert_shown(&world, "one", "in herdr", "w2:p2");
    // So does registering again.
    one.run(&["register"]).ok();
    assert_shown(&world, "one", "in herdr", "w1:p1");
}
