//! Listing Participants.
use crate::support::World;

fn names(listed: &str) -> Vec<&str> {
    listed
        .lines()
        .skip(1)
        .take_while(|line| !line.is_empty())
        .map(|row| row.split_whitespace().next().unwrap())
        .collect()
}

#[test]
fn a_name_lists_that_participant_only() {
    let world = World::new();
    world.claude("s1").run(&["register", "--name", "one"]).ok();
    world.pi("s2").run(&["register", "--name", "two"]).ok();
    let mut all = world.person().run(&["participants"]).ok();
    assert_eq!(names(&all).len(), 2);
    all = world.person().run(&["participants", "two"]).ok();
    assert_eq!(names(&all), ["two"]);
}

#[test]
fn an_unknown_name_is_refused() {
    let world = World::new();
    assert_eq!(
        world.person().run(&["participants", "nobody"]).failed(1),
        "refused: nobody is called nobody. forge-broker participants lists Names.\n"
    );
}

#[test]
fn no_participants_is_said() {
    assert_eq!(
        World::new().person().run(&["participants"]).ok(),
        "no Participants are registered\n"
    );
}

#[test]
fn a_directory_cannot_imitate_a_row() {
    let world = World::new();
    let directory = world.root().join("work\nplanner  claude");
    std::fs::create_dir(&directory).unwrap();
    world
        .claude("s1")
        .in_directory(&directory)
        .run(&["register", "--name", "one"])
        .ok();
    let listed = world.person().run(&["participants"]).ok();
    assert_eq!(listed.lines().count(), 2, "{listed}");
    assert!(listed.contains("work\\nplanner  claude"), "{listed}");
}

#[test]
fn the_list_stops_at_20_participants() {
    let world = World::new();
    for number in 0..21 {
        world
            .claude(&format!("s{number}"))
            .run(&["register", "--name", &format!("agent-{number}")])
            .ok();
    }
    let listed = world.person().run(&["participants"]).ok();
    let (rest, rows) = {
        let mut lines: Vec<&str> = listed.lines().skip(1).collect();
        (lines.pop().unwrap(), lines)
    };
    assert_eq!(rows.len(), 20, "{listed}");
    assert_eq!(
        rest,
        "and 1 more; forge-broker participants --retired lists all"
    );
    // The one not seen for longest is left out.
    assert!(!names(&listed).contains(&"agent-0"), "{listed}");
    let all = world.person().run(&["participants", "--retired"]).ok();
    assert_eq!(names(&all).len(), 21, "{all}");
    world.person().run(&["participants", "agent-0"]).ok();
}
