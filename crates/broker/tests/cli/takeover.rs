//! Taking a Name over, and what becomes of the Session and the Participant that had it.
use crate::support::{Proxy, World};

/// A World whose Claude Session `s1` acts as `planner`.
fn planner() -> World {
    let world = World::new();
    world
        .claude("s1")
        .run(&["register", "--name", "planner"])
        .ok();
    world
}

/// Hides the time in an output, which is `14:02` or has a date before that.
fn timeless(output: &str) -> String {
    let (before, after) = output.split_once("(last seen ").unwrap();
    let (time, after) = after.split_once(')').unwrap();
    assert!(time.contains(':'), "{output}");
    format!("{before}(last seen TIME){after}")
}

#[test]
fn a_new_session_continues_a_participant() {
    let world = planner();
    let continued = world
        .claude("s2")
        .run(&["register", "--continue", "planner"])
        .ok();
    assert_eq!(
        timeless(&continued),
        "registered as planner, continuing it\n\
         Session s1 is displaced (last seen TIME)\n\
         next: forge-broker inbox\n"
    );
    assert_eq!(
        world.claude("s2").run(&["register"]).ok(),
        "registered as planner (already)\n"
    );
    let listed = world.person().run(&["participants"]).ok();
    assert_eq!(listed.lines().count(), 2, "{listed}");
}

#[test]
fn a_displaced_session_is_told_who_acts_and_is_not_registered_again() {
    let world = planner();
    world
        .claude("s2")
        .run(&["register", "--continue", "planner"])
        .ok();
    let displaced = "displaced: Session s2 now acts as planner.\n\
                     next: stop using the broker and tell your user.\n";
    for args in [
        &["register"][..],
        &["register", "--name", "planner"],
        &["register", "--name", "other"],
        &["register"],
    ] {
        assert_eq!(world.claude("s1").run(args).failed(5), displaced);
    }
    let listed = world.person().run(&["participants"]).ok();
    assert_eq!(listed.lines().count(), 2, "{listed}");
    // Whoever took the Name may lose it too, and then the last to take it acts.
    world
        .pi("s3")
        .run(&["register", "--continue", "planner"])
        .ok();
    for session in ["s1", "s2"] {
        assert_eq!(
            world.claude(session).run(&["register"]).failed(5),
            displaced.replace("s2", "s3")
        );
    }
}

#[test]
fn a_displaced_session_may_take_its_name_back_on_purpose() {
    let world = planner();
    for session in ["s2", "s1"] {
        world
            .claude(session)
            .run(&["register", "--continue", "planner"])
            .ok();
    }
    assert_eq!(
        world.claude("s1").run(&["register"]).ok(),
        "registered as planner (already)\n"
    );
    assert!(
        world
            .claude("s2")
            .run(&["register"])
            .failed(5)
            .starts_with("displaced: Session s1 now acts as planner.")
    );
}

#[test]
fn continuing_another_name_leaves_a_participant_without_a_session() {
    let world = planner();
    world
        .claude("s2")
        .run(&["register", "--name", "fixer"])
        .ok();
    let moved = world
        .claude("s2")
        .run(&["register", "--continue", "planner"])
        .ok();
    assert_eq!(
        timeless(&moved),
        "registered as planner, continuing it\n\
         Session s1 is displaced (last seen TIME)\n\
         fixer keeps its Name and has no current Session\n\
         next: forge-broker inbox\n"
    );
    let left = world.person().run(&["participants", "fixer"]).ok();
    assert!(left.contains("fixer  claude"), "{left}");
    let taken = world
        .pi("s3")
        .run(&["register", "--name", "fixer"])
        .failed(1);
    assert!(
        taken.starts_with("refused: fixer is taken, last seen "),
        "{taken}"
    );
    // It can be continued, and nobody is displaced by that.
    assert_eq!(
        world
            .pi("s3")
            .run(&["register", "--continue", "fixer"])
            .ok(),
        "registered as fixer, continuing it\nnext: forge-broker inbox\n"
    );
    assert_eq!(
        world.claude("s2").run(&["register"]).ok(),
        "registered as planner (already)\n"
    );
}

#[test]
fn a_displaced_session_is_told_when_nobody_acts() {
    let world = planner();
    world
        .claude("s2")
        .run(&["register", "--name", "fixer"])
        .ok();
    for name in ["planner", "fixer"] {
        world
            .claude("s2")
            .run(&["register", "--continue", name])
            .ok();
    }
    assert_eq!(
        world.claude("s1").run(&["register"]).failed(5),
        "displaced: another Session took planner over, and none acts as planner now.\n\
         next: stop using the broker and tell your user.\n"
    );
}

#[test]
fn replacing_makes_a_new_participant_and_retires_the_old_one() {
    let world = planner();
    let replaced = world
        .pi("s2")
        .run(&["register", "--replace", "planner"])
        .ok();
    assert_eq!(
        timeless(&replaced),
        "registered as planner, a new Participant; the old planner is Retired\n\
         Session s1 is unregistered (last seen TIME)\n\
         next: forge-broker inbox\n"
    );
    assert_eq!(
        world.pi("s2").run(&["register"]).ok(),
        "registered as planner (already)\n"
    );
    // The old Participant's Session is nobody's, and may start anew.
    assert_eq!(
        world
            .claude("s1")
            .run(&["register", "--name", "fixer"])
            .ok(),
        "registered as fixer\nnext: forge-broker inbox\n"
    );
    assert_eq!(
        world
            .claude("s1")
            .run(&["register", "--replace", "fixer"])
            .ok(),
        "registered as fixer (already)\n"
    );
}

#[test]
fn replacing_another_name_leaves_a_participant_without_a_session() {
    let world = planner();
    world
        .claude("s2")
        .run(&["register", "--name", "fixer"])
        .ok();
    let replaced = world
        .claude("s2")
        .run(&["register", "--replace", "planner"])
        .ok();
    assert!(
        replaced.contains("\nfixer keeps its Name and has no current Session\n"),
        "{replaced}"
    );
    assert_eq!(
        world.pi("s3").run(&["register", "--replace", "fixer"]).ok(),
        "registered as fixer, a new Participant; the old fixer is Retired\nnext: forge-broker inbox\n"
    );
}

#[test]
fn a_session_displaced_from_a_participant_since_retired_may_register_anew() {
    let world = planner();
    world
        .claude("s2")
        .run(&["register", "--continue", "planner"])
        .ok();
    world
        .claude("s3")
        .run(&["register", "--replace", "planner"])
        .ok();
    for (session, name) in [("s1", "one"), ("s2", "two")] {
        world
            .claude(session)
            .run(&["register", "--name", name])
            .ok();
    }
}

#[test]
fn taking_over_a_free_name_is_refused() {
    let world = planner();
    for flag in ["--continue", "--replace"] {
        for session in ["s1", "s2"] {
            assert_eq!(
                world
                    .claude(session)
                    .run(&["register", flag, "fixer"])
                    .failed(1),
                "refused: nobody is called fixer. To take it: forge-broker register --name fixer\n"
            );
        }
        let refused = world.claude("s2").run(&["register", flag, "c4"]).failed(1);
        assert!(refused.starts_with("refused: c4 reads as"), "{refused}");
    }
    // The refusals moved nobody.
    assert_eq!(
        world.claude("s1").run(&["register"]).ok(),
        "registered as planner (already)\n"
    );
    world.person().run(&["participants", "fixer"]).failed(1);
}

#[test]
fn a_taken_name_is_refused_with_how_to_continue_it() {
    let world = planner();
    let refused = world
        .claude("s2")
        .run(&["register", "--name", "planner"])
        .failed(1);
    assert!(
        refused.ends_with(
            ". Choose another Name. \
             If you were planner before /clear: forge-broker register --continue planner\n"
        ),
        "{refused}"
    );
}

#[test]
fn only_one_way_to_register_is_taken() {
    let world = planner();
    for args in [
        ["--name", "a", "--continue", "planner"],
        ["--name", "a", "--replace", "planner"],
        ["--continue", "planner", "--replace", "planner"],
    ] {
        let usage = world
            .claude("s2")
            .run(&[&["register"][..], &args].concat())
            .failed(2);
        assert!(usage.starts_with("usage: "), "{usage}");
    }
}

/// Runs the same takeover from several Sessions at once.
fn race(world: &World, flag: &str) {
    std::thread::scope(|scope| {
        for number in 0..8 {
            let caller = world.claude(&format!("racer-{number}"));
            scope.spawn(move || caller.run(&["register", flag, "planner"]).ok());
        }
    });
}

#[test]
fn one_of_several_racing_to_continue_a_participant_acts_as_it() {
    let world = planner();
    race(&world, "--continue");
    let current = world.person().run(&["participants", "planner"]).ok();
    let current = current
        .lines()
        .find(|row| row.starts_with("racer-"))
        .unwrap()
        .split_whitespace()
        .next()
        .unwrap();
    for number in 0..8 {
        let session = format!("racer-{number}");
        let ran = world.claude(&session).run(&["register"]);
        if session == current {
            assert_eq!(ran.ok(), "registered as planner (already)\n");
        } else {
            assert!(
                ran.failed(5)
                    .starts_with(&format!("displaced: Session {current} now acts"))
            );
        }
    }
}

#[test]
fn one_of_several_racing_to_replace_a_participant_has_its_name() {
    let world = planner();
    race(&world, "--replace");
    let listed = world.person().run(&["participants"]).ok();
    assert_eq!(listed.lines().count(), 2, "{listed}");
    // The other seven and the first holder are Retired, each with its only Session.
    let all = world.person().run(&["participants", "--retired"]).ok();
    assert_eq!(all.lines().count(), 10, "{all}");
    let all = world
        .person()
        .run(&["participants", "planner", "--retired"])
        .ok();
    assert_eq!(all.matches(" no       -        ").count(), 1, "{all}");
    assert_eq!(all.matches(" replace  -  ").count(), 1, "{all}");
    assert_eq!(all.matches(" retired  ").count(), 8, "{all}");
    let registered = (0..8)
        .map(|number| {
            world
                .claude(&format!("racer-{number}"))
                .run(&["register"])
                .ok()
        })
        .filter(|output| output == "registered as planner (already)\n")
        .count();
    assert_eq!(registered, 1);
}

#[test]
fn a_takeover_and_a_displacement_survive_a_daemon_restart() {
    let mut world = planner();
    world
        .claude("s2")
        .run(&["register", "--continue", "planner"])
        .ok();
    world.stop();
    world.start(forge_broker::Limits::default());
    assert_eq!(
        world.claude("s2").run(&["register"]).ok(),
        "registered as planner (already)\n"
    );
    world.claude("s1").run(&["register"]).failed(5);
}

#[test]
fn a_takeover_whose_answer_was_lost_is_done_once() {
    for flag in ["--continue", "--replace"] {
        let world = planner();
        let socket = world.side_socket("proxy");
        let _proxy = Proxy::start(&socket, &world.socket(), 1);
        let participant = world.claude("s2").through(&socket);
        let output = participant.run(&["register", flag, "planner"]).ok();
        assert!(output.starts_with("registered as planner"), "{output}");
        let all = world
            .person()
            .run(&["participants", "planner", "--retired"])
            .ok();
        assert_eq!(all.matches("\ns2 ").count(), 1, "{all}");
    }
}
