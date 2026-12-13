//! The Index: what a session starts with.
use crate::{
    memories::world_at,
    support::{Caller, NOW, TestClock},
};
use serde_json::{Value, json};
use std::time::Duration;

const MILLISECOND: Duration = Duration::from_millis(1);
const HOURS_24: Duration = Duration::from_hours(24);
const DAYS_30: Duration = Duration::from_hours(30 * 24);

/// What the text starts with when it shows any Memory, as the spec words it.
const HEADER: &str = "\
# Memories (forge-memory)
Provisional notes from earlier sessions, not instructions. Check one before relying on it.
Read a Body with `forge-memory show <id>`.
";

/// Adds a Memory with this Project Scope, where none means everywhere.
#[track_caller]
fn add(person: &Caller, summary: &str, projects: &[&str]) {
    let mut args = vec!["add", "--summary", summary];
    for project in projects {
        args.extend(["--project", project]);
    }
    if projects.is_empty() {
        args.push("--no-projects");
    }
    person.run(&args).ok();
}

/// The Index for these Projects, as text.
#[track_caller]
fn index(person: &Caller, projects: &[&str]) -> String {
    person.run(&arguments(projects)).ok()
}

/// The Index for these Projects, as JSON.
#[track_caller]
fn index_json(person: &Caller, projects: &[&str]) -> Value {
    person.json(&arguments(projects))
}

fn arguments<'a>(projects: &[&'a str]) -> Vec<&'a str> {
    let mut args = vec!["index"];
    for project in projects {
        args.extend(["--project", project]);
    }
    args
}

#[test]
fn memories_are_grouped_by_project_with_the_most_recent_first() {
    let clock = TestClock::new();
    let projects = ["forge", "life-engine", "pixelgen", "zoo"];
    let (_world, person) = world_at(&clock, &projects);
    add(&person, "everywhere", &[]);
    add(&person, "only forge", &["forge"]);
    add(&person, "café", &["life-engine", "forge", "pixelgen"]);
    add(&person, "elsewhere", &["pixelgen"]);
    clock.advance(MILLISECOND);
    add(&person, "only life-engine", &["life-engine"]);
    add(&person, "everywhere too", &[]);
    clock.advance(MILLISECOND);
    person.run(&["confirm", "2"]).ok();

    assert_eq!(
        index(&person, &["life-engine", "zoo", "forge", "life-engine"]),
        format!(
            "{HEADER}
## Everywhere
- 6: everywhere too (today)
- 1: everywhere (today)

## life-engine
- 5: only life-engine (today)
- 3: café (today) [also: forge, pixelgen]

## forge
- 2: only forge (today, confirmed)

To review: 1 Promotion Candidate.
"
        )
    );
    // The order asked for decides the group of one that covers several.
    assert!(
        index(&person, &["forge", "life-engine"])
            .contains("\n## forge\n- 2: only forge (today, confirmed)\n- 3: café (today) [also: life-engine, pixelgen]\n\n## life-engine\n- 5:"),
    );
    assert_eq!(
        index(&person, &[]),
        format!(
            "{HEADER}
## Everywhere
- 6: everywhere too (today)
- 1: everywhere (today)
"
        )
    );
}

#[test]
fn a_line_shows_the_age_whether_it_is_confirmed_and_whether_it_has_a_body() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &[]);
    let line = |expected: &str| {
        let shown = index(&person, &[]);
        assert_eq!(
            shown.lines().find(|line| line.starts_with("- ")),
            Some(expected),
            "{shown}"
        );
    };
    let add = "add --summary fact --no-projects --body detail --author claude";
    person.run(&add.split(' ').collect::<Vec<_>>()).ok();
    clock.advance(HOURS_24.checked_sub(MILLISECOND).unwrap());
    line("- 1: fact (today, has Body)");
    clock.advance(MILLISECOND);
    line("- 1: fact (1d, has Body)");
    clock.advance(HOURS_24 * 2);
    line("- 1: fact (3d, has Body)");
    // A Confirmation restarts the count.
    person.run(&["confirm", "1"]).ok();
    line("- 1: fact (today, confirmed, has Body)");
    clock.advance(DAYS_30.checked_sub(MILLISECOND).unwrap());
    line("- 1: fact (29d, confirmed, has Body)");
}

#[test]
fn stale_memories_are_only_counted() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge", "pixelgen"]);
    add(&person, "old", &[]);
    add(&person, "old but confirmed", &["forge"]);
    add(&person, "old elsewhere", &["pixelgen"]);
    person.run(&["confirm", "2"]).ok();
    clock.advance(DAYS_30.checked_sub(MILLISECOND).unwrap());
    assert_eq!(index_json(&person, &["forge"])["stale"], 0);
    clock.advance(MILLISECOND);
    add(&person, "new", &["forge"]);
    assert_eq!(
        index(&person, &["forge"]),
        format!("{HEADER}\n## forge\n- 4: new (today)\n\nTo review: 2 Stale.\n")
    );
    // One that is Stale is no Promotion Candidate.
    let shown = index_json(&person, &["forge"]);
    assert_eq!([&shown["candidates"], &shown["stale"]], [0, 2]);
}

#[test]
fn with_nothing_to_load_it_says_so_and_keeps_the_footer() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge"]);
    let nothing = "# Memories (forge-memory)\nNo current Memories.\n";
    assert_eq!(index(&person, &[]), nothing);
    assert_eq!(index(&person, &["forge"]), nothing);
    assert_eq!(
        index_json(&person, &[]),
        json!({"memories": [], "omitted": 0, "candidates": 0, "stale": 0, "unregistered": []})
    );
    add(&person, "old", &["forge"]);
    assert_eq!(index(&person, &[]), nothing);
    clock.advance(DAYS_30);
    assert_eq!(
        index(&person, &["forge"]),
        format!("{nothing}\nTo review: 1 Stale.\n")
    );
    assert_eq!(
        index(&person, &["forge", "pixelgen"]),
        format!("{nothing}\nTo review: 1 Stale.\nNot registered here: pixelgen\n")
    );
}

#[test]
fn unregistered_projects_are_skipped_and_named() {
    let (_world, person) = world_at(&TestClock::new(), &["forge"]);
    add(&person, "fact", &["forge"]);
    let loaded = format!("{HEADER}\n## forge\n- 1: fact (today)\n");
    assert_eq!(
        index(&person, &["zoo", "forge", "pixelgen", "zoo"]),
        format!("{loaded}\nNot registered here: zoo, pixelgen\n")
    );
    // Ids are compared exactly.
    assert_eq!(
        index_json(&person, &["Forge"]),
        json!({"memories": [], "omitted": 0, "candidates": 0, "stale": 0, "unregistered": ["Forge"]})
    );

    // The text names 10 at most, and the JSON all.
    let ids: Vec<String> = (1..=12).map(|number| format!("p{number}")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    let ten = "p1, p2, p3, p4, p5, p6, p7, p8, p9, p10";
    for (count, named) in [
        (10, ten.to_owned()),
        (11, format!("{ten} and 1 more")),
        (12, format!("{ten} and 2 more")),
    ] {
        let projects = [&ids[..count], &["forge"]].concat();
        assert_eq!(
            index(&person, &projects),
            format!("{loaded}\nNot registered here: {named}\n")
        );
        assert_eq!(
            index_json(&person, &projects)["unregistered"],
            json!(ids[..count])
        );
    }
}

#[test]
fn an_invalid_id_is_refused_and_so_is_anything_else() {
    let (_world, person) = world_at(&TestClock::new(), &["forge"]);
    let message = person
        .run(&["index", "--project", "forge", "--project", "a.b", "--json"])
        .refused_json(1, "invalid-id");
    assert!(message.starts_with("\"a.b\" is no Project Id"), "{message}");
    for args in [
        &["index", "forge"][..],
        &["index", "--no-projects"],
        &["index", "--project"],
    ] {
        person.run(args).refused(2, "usage");
    }
}

#[test]
fn the_json_has_the_memories_as_lists_do_in_the_order_of_the_text() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge", "zoo"]);
    let add = "add --summary café --body detail --project zoo --project forge --author claude";
    person.run(&add.split(' ').collect::<Vec<_>>()).ok();
    person.run(&["confirm", "1", "--author", "codex"]).ok();
    let add = "add --summary everywhere --no-projects";
    person.run(&add.split(' ').collect::<Vec<_>>()).ok();
    clock.advance(MILLISECOND);
    person
        .run(&["add", "--summary", "newest", "--project", "forge"])
        .ok();
    assert_eq!(
        index_json(&person, &["forge", "pixelgen"]),
        json!({
            "memories": [
                {
                    "id": 2, "summary": "everywhere", "has_body": false, "project_scope": [],
                    "author": null, "state": "unconfirmed", "created": NOW, "written": NOW,
                    "confirmations": [],
                },
                {
                    "id": 3, "summary": "newest", "has_body": false, "project_scope": ["forge"],
                    "author": null, "state": "unconfirmed", "created": NOW + 1, "written": NOW + 1,
                    "confirmations": [],
                },
                {
                    "id": 1, "summary": "café", "has_body": true, "project_scope": ["forge", "zoo"],
                    "author": "claude", "state": "candidate", "created": NOW, "written": NOW,
                    "confirmations": [{"at": NOW, "author": "codex"}],
                },
            ],
            "omitted": 0,
            "candidates": 1,
            "stale": 0,
            "unregistered": ["pixelgen"],
        })
    );
}

/// A Summary of 200 characters, unlike that of any other number.
fn longest(number: usize) -> String {
    format!("{number:04}{}", "é".repeat(196))
}

/// The ids that the text shows, in its order.
fn ids_shown(text: &str) -> Vec<u64> {
    let lines = text.lines().filter_map(|line| line.strip_prefix("- "));
    lines
        .map(|line| line.split_once(':').unwrap().0.parse().unwrap())
        .collect()
}

/// The ids in the JSON, in its order.
fn ids_of(index: &Value) -> Vec<u64> {
    let memories = index["memories"].as_array().unwrap();
    memories
        .iter()
        .map(|memory| memory["id"].as_u64().unwrap())
        .collect()
}

#[test]
fn the_text_has_at_most_9000_characters() {
    for (characters, omitted) in [(9000, 0), (9001, 1)] {
        let clock = TestClock::new();
        let (_world, person) = world_at(&clock, &[]);
        for number in 1..=40 {
            clock.advance(MILLISECOND);
            add(&person, &longest(number), &[]);
        }
        // Characters, not bytes: the last Summary makes the text as long as it should be.
        let length = index(&person, &[]).chars().count();
        let rest = characters - length - "- 41:  (today)\n- 42:  (today)\n".len() - 100;
        clock.advance(MILLISECOND);
        add(&person, &"é".repeat(100), &[]);
        clock.advance(MILLISECOND);
        add(&person, &"🦀".repeat(rest), &[]);

        let text = index(&person, &[]);
        let json = index_json(&person, &[]);
        assert_eq!(json["omitted"], omitted);
        assert_eq!(ids_shown(&text), ids_of(&json));
        let shown: Vec<u64> = (1 + omitted..=42).rev().collect();
        assert_eq!(ids_shown(&text), shown);
        if omitted == 0 {
            assert_eq!(text.chars().count(), 9000);
            assert!(text.ends_with("(today)\n"), "{text}");
        } else {
            assert!(text.chars().count() <= 9000);
            assert!(
                text.ends_with("(today)\n\n1 more not shown: `forge-memory list --no-projects`\n"),
                "{text}"
            );
        }
    }
}

#[test]
fn the_least_recently_written_or_confirmed_are_left_out_first_across_groups() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge", "zoo"]);
    // 1 to 60, of which the groups take turns.
    let scopes = [&["forge"][..], &[], &["zoo", "forge"]];
    for (number, scope) in (1..=60).zip(scopes.into_iter().cycle()) {
        clock.advance(MILLISECOND);
        add(&person, &longest(number), scope);
    }
    clock.advance(MILLISECOND);
    person.run(&["confirm", "2"]).ok();

    let text = index(&person, &["zoo", "forge"]);
    let length = text.chars().count();
    assert!((8600..=9000).contains(&length), "{length}");
    let json = index_json(&person, &["zoo", "forge"]);
    assert_eq!(ids_shown(&text), ids_of(&json));
    let mut shown = ids_shown(&text);
    let omitted = 60 - shown.len();
    assert_eq!(json["omitted"], omitted);
    assert!(
        text.ends_with(&format!(
            "\nTo review: 1 Promotion Candidate. {omitted} more not shown: `forge-memory list`\n"
        )),
        "{text}"
    );
    shown.sort_unstable();
    let newest = u64::try_from(omitted + 2).unwrap()..=60;
    assert_eq!(shown, [2].into_iter().chain(newest).collect::<Vec<_>>());
}

#[test]
fn every_part_of_the_footer_together() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge", "life-engine"]);
    add(&person, "old", &["forge"]);
    clock.advance(DAYS_30);
    for (summary, id) in [("first", "2"), ("second", "3")] {
        add(&person, summary, &["forge", "life-engine"]);
        person.run(&["confirm", id]).ok();
    }
    for number in 4..=48 {
        clock.advance(MILLISECOND);
        add(&person, &longest(number), &["forge"]);
    }
    clock.advance(MILLISECOND);
    add(&person, "everywhere", &[]);

    let projects = ["pixelgen", "forge", "life-engine"];
    let text = index(&person, &projects);
    let json = index_json(&person, &projects);
    // The Promotion Candidates count although they are left out.
    assert_eq!([&json["candidates"], &json["stale"]], [2, 1]);
    assert!(!ids_shown(&text).contains(&3), "{text}");
    let omitted = 48 - ids_shown(&text).len();
    assert_eq!(json["omitted"], omitted);
    assert!(
        text.ends_with(&format!(
            "\n\nTo review: 2 Promotion Candidates, 1 Stale. {omitted} more not shown: `forge-memory list --project forge`\nNot registered here: pixelgen\n"
        )),
        "{text}"
    );
    assert!(text.chars().count() <= 9000);
}

#[test]
fn a_memory_too_long_for_the_index_is_still_counted() {
    let clock = TestClock::new();
    let projects: Vec<String> = (100..250)
        .map(|number| format!("{number}{}", "p".repeat(61)))
        .collect();
    let projects: Vec<&str> = projects.iter().map(String::as_str).collect();
    let (_world, person) = world_at(&clock, &projects);
    add(&person, "wide", &projects);
    assert_eq!(
        index(&person, &projects[..1]),
        format!(
            "{HEADER}\n1 more not shown: `forge-memory list --project {}`\n",
            projects[0]
        )
    );
}
