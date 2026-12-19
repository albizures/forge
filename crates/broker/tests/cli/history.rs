//! Which Sessions acted as a Participant, and which Participants are Retired.
use crate::support::World;

/// The rows of a Participant's Session history as `participants` prints it, with every time replaced.
fn history(listed: &str, heading: &str) -> Vec<String> {
    listed
        .lines()
        .skip_while(|line| *line != heading)
        .skip(2)
        .take_while(|line| !line.is_empty())
        .map(|line| {
            let words = line.split_whitespace();
            words
                .map(|word| if is_time(word) { "TIME" } else { word })
                .collect::<Vec<_>>()
                .join(" ")
        })
        .collect()
}

fn is_time(word: &str) -> bool {
    word.len() == 5 && word.as_bytes()[2] == b':'
}

/// The first column of the list of Participants.
fn names(listed: &str) -> Vec<&str> {
    listed
        .lines()
        .skip(1)
        .take_while(|line| !line.is_empty())
        .map(|row| row.split_whitespace().next().unwrap())
        .collect()
}

#[test]
fn a_participant_shows_each_period_of_its_sessions() {
    let world = World::new();
    let root = world.root().display().to_string();
    world
        .claude("s1")
        .run(&["register", "--name", "planner"])
        .ok();
    world
        .claude("s1")
        .run(&["register", "--name", "planner"])
        .ok();
    let elsewhere = world.pi("s2").in_directory(world.root());
    elsewhere.run(&["register", "--continue", "planner"]).ok();
    world
        .claude("s3")
        .run(&["register", "--name", "fixer"])
        .ok();
    elsewhere.run(&["register", "--continue", "fixer"]).ok();
    world
        .claude("s1")
        .run(&["register", "--continue", "planner"])
        .ok();
    let listed = world.person().run(&["participants", "planner"]).ok();
    assert_eq!(names(&listed), ["planner"]);
    assert_eq!(
        listed
            .lines()
            .nth(4)
            .unwrap()
            .split_whitespace()
            .collect::<Vec<_>>(),
        ["SESSION", "VENDOR", "BEGAN", "CLOSED", "SEEN", "DIRECTORY"]
    );
    assert_eq!(
        history(&listed, "Sessions of planner, the latest first"),
        [
            format!("s1 claude TIME continue - TIME {root}/work"),
            format!("s2 pi TIME continue TIME moved TIME {root}"),
            format!("s1 claude TIME register TIME displaced TIME {root}/work"),
        ]
    );
    // The vendor and directory of the Participant are those of its current Session.
    assert!(listed.contains("planner  claude"), "{listed}");
    let listed = world.person().run(&["participants"]).ok();
    assert!(!listed.contains("Sessions of"), "{listed}");
}

#[test]
fn retired_participants_are_shown_only_when_asked_for() {
    let world = World::new();
    let root = world.root().display().to_string();
    let session = |session: &str, args: &[&str]| world.claude(session).run(args).ok();
    session("s1", &["register", "--name", "planner"]);
    session("s2", &["register", "--replace", "planner"]);
    // The old Participant's Session can take only the Name's new holder over.
    session("s1", &["register", "--continue", "planner"]);

    assert_eq!(
        names(&world.person().run(&["participants"]).ok()),
        ["planner"]
    );
    let current = [
        format!("s1 claude TIME continue - TIME {root}/work"),
        format!("s2 claude TIME replace TIME displaced TIME {root}/work"),
    ];
    let heading = "Sessions of planner, the latest first";
    let listed = world.person().run(&["participants", "planner"]).ok();
    assert_eq!(names(&listed), ["planner"]);
    assert_eq!(history(&listed, heading), current);

    let listed = world.person().run(&["participants", "--retired"]).ok();
    assert_eq!(names(&listed), ["planner", "planner"]);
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
            "RETIRED",
            "DIRECTORY"
        ]
    );
    assert_eq!(rows[1][3..7], ["yes", "no", "no", "-"]);
    assert!(is_time(rows[2][6]), "{listed}");

    let listed = world
        .person()
        .run(&["participants", "planner", "--retired"])
        .ok();
    assert_eq!(history(&listed, heading), current);
    assert_eq!(
        history(
            &listed,
            "Sessions of planner, which is Retired, the latest first"
        ),
        [format!(
            "s1 claude TIME register TIME retired TIME {root}/work"
        )]
    );
}

#[test]
fn a_history_stops_at_20_sessions() {
    let world = World::new();
    world.claude("s0").run(&["register", "--name", "one"]).ok();
    for number in 1..21 {
        world
            .claude(&format!("s{number}"))
            .run(&["register", "--continue", "one"])
            .ok();
    }
    let heading = "Sessions of one, the latest first";
    let listed = world.person().run(&["participants", "one"]).ok();
    let rows = history(&listed, heading);
    assert_eq!(rows.len(), 21, "{listed}");
    assert_eq!(
        rows[20],
        "and 1 more; forge-broker participants one --retired lists all"
    );
    let all = world
        .person()
        .run(&["participants", "one", "--retired"])
        .ok();
    let rows = history(&all, heading);
    assert_eq!(rows.len(), 21, "{all}");
    assert!(rows[20].starts_with("s0 "), "{all}");
}
