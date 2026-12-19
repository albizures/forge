//! Registering a Name.
use crate::support::World;

#[test]
fn a_registered_participant_is_listed() {
    let world = World::new();
    let registered = world
        .claude("session-1")
        .run(&["register", "--name", "planner"])
        .ok();
    assert_eq!(
        registered,
        "registered as planner\nnext: forge-broker inbox\n"
    );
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
    assert_eq!(rows.len(), 2, "{listed}");
    assert_eq!(rows[1][..2], ["planner", "claude"]);
    assert_eq!(
        rows[1].last(),
        Some(&world.root().join("work").to_str().unwrap())
    );
    // The time it was last seen, after a date if that was not today.
    let seen = rows[1][rows[1].len() - 5];
    assert!(seen.len() == 5 && seen.as_bytes()[2] == b':', "{seen}");
}

#[test]
fn a_name_is_generated_when_none_is_given() {
    let world = World::new();
    for (caller, prefix) in [(world.claude("s1"), "claude-"), (world.pi("s2"), "pi-")] {
        let output = caller.run(&["register"]).ok();
        let name = output
            .lines()
            .next()
            .unwrap()
            .strip_prefix("registered as ")
            .unwrap();
        let suffix = name.strip_prefix(prefix).unwrap();
        assert_eq!(suffix.len(), 4, "{name}");
        assert!(
            suffix
                .bytes()
                .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()),
            "{name}"
        );
        world.person().run(&["participants", name]).ok();
    }
}

#[test]
fn registering_again_prints_the_name_and_changes_nothing() {
    let world = World::new();
    let participant = world.claude("s1");
    participant.run(&["register", "--name", "planner"]).ok();
    let elsewhere = participant.clone().in_directory(world.root());
    for args in [&["register"][..], &["register", "--name", "planner"]] {
        assert_eq!(
            elsewhere.run(args).ok(),
            "registered as planner (already)\n"
        );
    }
    let listed = world.person().run(&["participants"]).ok();
    assert_eq!(listed.lines().count(), 2, "{listed}");
    let directory = world.root().join("work");
    assert!(listed.trim_end().ends_with(directory.to_str().unwrap()));
}

#[test]
fn a_different_name_is_refused() {
    let world = World::new();
    let participant = world.claude("s1");
    participant.run(&["register", "--name", "planner"]).ok();
    assert_eq!(
        participant
            .run(&["register", "--name", "reviewer"])
            .failed(1),
        "refused: this Session is already planner. There is no renaming.\n"
    );
    world.person().run(&["participants", "reviewer"]).failed(1);
}

#[test]
fn a_taken_name_is_refused_with_when_its_holder_was_last_seen() {
    let world = World::new();
    world
        .claude("s1")
        .run(&["register", "--name", "planner"])
        .ok();
    let refused = world
        .pi("s2")
        .run(&["register", "--name", "planner"])
        .failed(1);
    assert!(
        refused.starts_with("refused: planner is taken, last seen "),
        "{refused}"
    );
    assert!(refused.contains(&format!(" in {}", world.root().join("work").display())));
    let listed = world.person().run(&["participants"]).ok();
    assert_eq!(listed.lines().count(), 2, "{listed}");
}

#[test]
fn names_follow_the_rules() {
    let world = World::new();
    let longest = "a".repeat(40);
    for (number, name) in ["a", "c", "c4a", "c-4", "cc4", "planner-2", "x--", &longest]
        .into_iter()
        .enumerate()
    {
        world
            .claude(&format!("good-{number}"))
            .run(&["register", "--name", name])
            .ok();
    }
    let too_long = "a".repeat(41);
    let refused_names = [
        "",
        "Planner",
        "planner_2",
        "2planner",
        "-planner",
        "pl nner",
        "planner@host",
        "plänner",
        "planner\n",
        "c4",
        "c0",
        "c12345",
        &too_long,
    ];
    for name in refused_names {
        let refused = world
            .claude("bad")
            .run(&["register", &format!("--name={name}")])
            .failed(1);
        assert!(refused.starts_with("refused: "), "{name}: {refused}");
    }
    let listed = world.person().run(&["participants"]).ok();
    assert_eq!(listed.lines().count(), 9, "{listed}");
}

#[test]
fn one_of_several_racing_for_a_name_gets_it() {
    let world = World::new();
    let codes: Vec<i32> = std::thread::scope(|scope| {
        let racers: Vec<_> = (0..8)
            .map(|number| {
                let caller = world.claude(&format!("s{number}"));
                scope.spawn(move || caller.run(&["register", "--name", "planner"]).code)
            })
            .collect();
        racers
            .into_iter()
            .map(|racer| racer.join().unwrap())
            .collect()
    });
    assert_eq!(codes.iter().filter(|code| **code == 0).count(), 1);
    assert_eq!(codes.iter().filter(|code| **code == 1).count(), 7);
}

#[test]
fn a_resumed_session_is_the_same_participant_after_a_daemon_restart() {
    let mut world = World::new();
    world
        .claude("s1")
        .run(&["register", "--name", "planner"])
        .ok();
    world.stop();
    world.start(forge_broker::Limits::default());
    assert_eq!(
        world.claude("s1").run(&["register"]).ok(),
        "registered as planner (already)\n"
    );
}
