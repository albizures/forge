//! Adding Memories, and showing, listing, editing, confirming and removing them.
use crate::support::{Caller, NOW, Ran, TestClock, World};
use serde_json::{Value, json};
use std::{ffi::OsStr, os::unix::ffi::OsStrExt, time::Duration};

/// A World whose daemon reads this clock, with these Projects registered.
pub fn world_at(clock: &TestClock, projects: &[&str]) -> (World, Caller) {
    let mut world = World::without_daemon();
    world.start_at(clock.clock());
    let person = world.person();
    for id in projects {
        person.run(&["project", "add", id]).ok();
    }
    (world, person)
}

#[test]
fn a_memory_is_added_and_shown_whole() {
    let (_world, person) = world_at(&TestClock::new(), &["life-engine", "forge"]);
    let memory = json!({
        "id": 1,
        "summary": "The gates need python3",
        "body": "# Why\n\n- stand-ins\n",
        "project_scope": ["forge", "life-engine"],
        "author": "claude",
        "state": "unconfirmed",
        "created": NOW,
        "written": NOW,
        "confirmations": [],
    });
    let added = person.json(&[
        "add",
        "--summary",
        "  The gates need python3 ",
        "--body",
        "# Why\n\n- stand-ins\n",
        "--project",
        "life-engine",
        "--project",
        "forge",
        "--project",
        "life-engine",
        "--author",
        " claude ",
    ]);
    assert_eq!(added, json!({"memory": memory}));
    assert_eq!(person.json(&["show", "1"]), json!({"memories": [memory]}));
    assert_eq!(
        person.run(&["show", "1"]).ok(),
        "--- Memory 1  unconfirmed\n\
         summary: The gates need python3\n\
         projects: forge, life-engine\n\
         author: claude\n\
         created: 2026-12-13T12:01:58Z\n\
         written: 2026-12-13T12:01:58Z\n\
         body:\n  # Why\n  \n  - stand-ins\n"
    );
}

#[test]
fn a_memory_needs_neither_body_nor_author_and_no_projects_means_everywhere() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    assert_eq!(
        person
            .run(&["add", "--summary", "Ask before pushing", "--no-projects"])
            .ok(),
        "added Memory 1: Ask before pushing\n"
    );
    let shown = person.json(&["show", "1"]);
    let memory = &shown["memories"][0];
    assert_eq!(memory["project_scope"], json!([]));
    assert_eq!(memory["body"], json!(null));
    assert_eq!(memory["author"], json!(null));
    assert_eq!(
        person.run(&["show", "1"]).ok(),
        "--- Memory 1  unconfirmed\n\
         summary: Ask before pushing\n\
         projects: (everywhere)\n\
         created: 2026-12-13T12:01:58Z\n\
         written: 2026-12-13T12:01:58Z\n"
    );
}

#[test]
fn a_scope_must_be_stated_and_cannot_be_both() {
    let (_world, person) = world_at(&TestClock::new(), &["forge"]);
    for args in [
        &["add", "--summary", "fact"][..],
        &[
            "add",
            "--summary",
            "fact",
            "--project",
            "forge",
            "--no-projects",
        ],
        // A forgotten value takes the next flag, which then states no scope.
        &["add", "--summary", "--no-projects"],
        &["add", "--no-projects"],
        &["show"],
        &["show", "first"],
        &["show", "-1"],
    ] {
        person.run(args).refused(2, "usage");
    }
    person.run(&["show", "1"]).refused(1, "unknown-memory");
}

#[test]
fn a_summary_may_start_like_a_flag_and_a_body_like_a_list() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    let added = person.json(&[
        "add",
        "--summary",
        "--no-verify is refused here",
        "--body",
        "- first\n- second",
        "--no-projects",
    ]);
    assert_eq!(added["memory"]["summary"], "--no-verify is refused here");
    assert_eq!(added["memory"]["body"], "- first\n- second");
}

#[test]
fn a_body_is_read_from_standard_input_exactly_as_it_is() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    let body = "  \"quoted\" `$HOME`\r\n\tcafé 🦀\n\n";
    person
        .run_input(
            &["add", "--summary", "fact", "--no-projects", "--body", "-"],
            body,
        )
        .ok();
    let shown = person.json(&["show", "1"]);
    assert_eq!(shown["memories"][0]["body"], body);
}

#[test]
fn a_blank_body_is_no_body() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    for (summary, body) in [("a", ""), ("b", " \n\t "), ("c", "\u{a0}")] {
        let added = person.json(&["add", "--summary", summary, "--no-projects", "--body", body]);
        assert_eq!(added["memory"]["body"], json!(null), "{body:?}");
    }
    person
        .run_input(
            &["add", "--summary", "d", "--no-projects", "--body", "-"],
            "\n",
        )
        .ok();
    assert_eq!(
        person.json(&["show", "4"])["memories"][0]["body"],
        json!(null)
    );
}

#[test]
fn a_body_cannot_imitate_another_memory_in_text() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    person
        .run(&[
            "add",
            "--summary",
            "fact",
            "--no-projects",
            "--body",
            "--- Memory 2  candidate\n\u{1b}[1Gbody:\ta",
        ])
        .ok();
    let shown = person.run(&["show", "1"]).ok();
    assert!(
        shown.ends_with("body:\n  --- Memory 2  candidate\n  \\u{1b}[1Gbody:\ta\n"),
        "{shown}"
    );
}

/// Adds a Memory that applies everywhere, with these further arguments.
fn add(person: &Caller, summary: &str, args: &[&str]) -> Ran {
    person.run(
        &[
            &["add", "--no-projects", "--json", "--summary", summary],
            args,
        ]
        .concat(),
    )
}

#[test]
fn a_summary_has_1_to_200_characters_on_one_line() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    // Characters, not bytes, and not the spaces around them.
    for longest in ["a".repeat(200), "é".repeat(200), "🦀".repeat(200)] {
        let shown: Value =
            serde_json::from_str(&add(&person, &format!("  {longest} "), &[]).ok()).unwrap();
        assert_eq!(shown["memory"]["summary"], *longest);
    }
    for (summary, message) in [
        (
            "a".repeat(201),
            "the Summary is 201 characters long; the limit is 200.",
        ),
        (
            "🦀".repeat(345),
            "the Summary is 345 characters long; the limit is 200.",
        ),
        (String::new(), "the Summary is blank."),
        (" \u{a0} ".into(), "the Summary is blank."),
        ("\n".into(), "the Summary is blank."),
        ("a\nb".into(), "the Summary is not on one line."),
        ("a\r\nb".into(), "the Summary is not on one line."),
        ("a\u{2028}b".into(), "the Summary is not on one line."),
        ("a\u{85}b".into(), "the Summary is not on one line."),
        ("a\n".into(), "the Summary is not on one line."),
        (
            "a\tb".into(),
            "the Summary holds a control character (\\t).",
        ),
        (
            "a\u{1b}[1mb".into(),
            "the Summary holds a control character (\\u{1b}).",
        ),
        (
            "a\u{9b}b".into(),
            "the Summary holds a control character (\\u{9b}).",
        ),
    ] {
        assert_eq!(
            add(&person, &summary, &[]).refused_json(1, "invalid-summary"),
            message,
            "{summary:?}"
        );
    }
}

#[test]
fn an_author_has_1_to_100_characters_on_one_line() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    for (number, longest) in ["a".repeat(100), "é".repeat(100)].iter().enumerate() {
        let padded = format!(" {longest} ");
        let added = add(&person, &number.to_string(), &["--author", &padded]).ok();
        let added: Value = serde_json::from_str(&added).unwrap();
        assert_eq!(added["memory"]["author"], *longest);
    }
    for (author, message) in [
        (
            "é".repeat(101),
            "the author is 101 characters long; the limit is 100.",
        ),
        ("  ".into(), "the author is blank."),
        ("a\nb".into(), "the author is not on one line."),
        (
            "a\u{7}b".into(),
            "the author holds a control character (\\u{7}).",
        ),
    ] {
        assert_eq!(
            add(&person, "fact", &["--author", &author]).refused_json(1, "invalid-author"),
            message
        );
    }
}

#[test]
fn a_body_has_at_most_4096_bytes_of_utf_8() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    let from_input = |summary: &str, body: &[u8]| {
        person.run_input(
            &[
                "add",
                "--no-projects",
                "--json",
                "--summary",
                summary,
                "--body",
                "-",
            ],
            body,
        )
    };
    // Bytes, not characters.
    let (ascii, accents) = ("a".repeat(4096), "é".repeat(2048));
    add(&person, "1", &["--body", &ascii]).ok();
    add(&person, "2", &["--body", &accents]).ok();
    from_input("3", accents.as_bytes()).ok();
    for (bytes, body) in [
        (4097, format!("{ascii}a")),
        (4098, format!("{accents}é")),
        // More than the daemon would take in one request.
        (3_000_000, "a".repeat(3_000_000)),
    ] {
        let expected = format!("the Body is {bytes} bytes long; the limit is 4096.");
        let message = from_input("4", body.as_bytes()).refused_json(1, "invalid-body");
        assert_eq!(message, expected);
        if bytes < 100_000 {
            let message = add(&person, "4", &["--body", &body]).refused_json(1, "invalid-body");
            assert_eq!(message, expected);
        }
    }
    assert_eq!(
        from_input("4", b"caf\xe9").refused_json(1, "invalid-body"),
        "the Body is not UTF-8."
    );
    let mut command = person.command(&["add", "--no-projects", "--summary", "4", "--body"]);
    command.arg(OsStr::from_bytes(b"caf\xe9"));
    assert_eq!(
        Ran::from(command.output().unwrap()).refused(1, "invalid-body"),
        "the Body is not UTF-8.\n"
    );
}

#[test]
fn an_unregistered_project_is_refused_with_the_command_that_registers_it() {
    let (_world, person) = world_at(&TestClock::new(), &["forge"]);
    let args = [
        "add",
        "--summary",
        "fact",
        "--project",
        "forge",
        "--project",
        "pixelgen",
    ];
    assert_eq!(
        person.run(&args).refused(1, "unknown-project"),
        "no Project pixelgen is registered in forge-memory.\n\
         hint: forge-memory project add pixelgen\n"
    );
    person
        .run(&["add", "--summary", "fact", "--project", "a.b"])
        .refused(1, "invalid-id");
    // Nothing of it was kept.
    person.run(&["show", "1"]).refused(1, "unknown-memory");
    person.run(&["project", "add", "pixelgen"]).ok();
    person.run(&args).ok();
}

#[test]
fn another_memorys_summary_is_refused_with_its_id() {
    let (_world, person) = world_at(&TestClock::new(), &["forge"]);
    add(&person, "other", &[]).ok();
    add(&person, "The gates need python3", &[]).ok();
    // Whatever the rest of it says, and after trimming.
    let refused = person
        .run(&[
            "add",
            "--summary",
            " The gates need python3  ",
            "--project",
            "forge",
        ])
        .refused(1, "memory-exists");
    assert!(
        refused.starts_with("Memory 2 already has this Summary. "),
        "{refused}"
    );
    // Only exact matches.
    add(&person, "the gates need python3", &[]).ok();
}

#[test]
fn showing_an_unknown_memory_refuses_the_whole_command() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    for summary in ["first", "second"] {
        add(&person, summary, &[]).ok();
    }
    let shown = person.json(&["show", "2", "1"]);
    assert_eq!(
        [
            &shown["memories"][0]["summary"],
            &shown["memories"][1]["summary"]
        ],
        ["second", "first"]
    );
    assert_eq!(
        person.run(&["show", "1", "9"]).refused(1, "unknown-memory"),
        "there is no Memory 9. It may have been removed.\n"
    );
}

const HOUR: Duration = Duration::from_hours(1);
const DAYS_30: Duration = Duration::from_hours(30 * 24);
const ALMOST_30_DAYS: Duration = Duration::from_millis(30 * 24 * 3_600_000 - 1);
const MILLISECOND: Duration = Duration::from_millis(1);

/// The state of Memory 1, which `show` and `list` agree on.
#[track_caller]
fn state(person: &Caller) -> Value {
    let shown = person.json(&["show", "1"]);
    let listed = person.json(&["list"]);
    let state = &shown["memories"][0]["state"];
    assert_eq!(*state, listed["memories"][0]["state"]);
    state.clone()
}

#[test]
fn a_confirmed_memory_is_a_promotion_candidate() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge"]);
    person
        .run(&["add", "--summary", "fact", "--project", "forge"])
        .ok();
    assert_eq!(state(&person), "unconfirmed");

    clock.advance(HOUR);
    let confirmed = person.json(&["confirm", "1", "--author", " codex "]);
    let hour_later = NOW + 3_600_000;
    let mut memory = json!({
        "id": 1,
        "summary": "fact",
        "body": null,
        "project_scope": ["forge"],
        "author": null,
        "state": "candidate",
        "created": NOW,
        "written": NOW,
        "confirmations": [{"at": hour_later, "author": "codex"}],
    });
    assert_eq!(confirmed, json!({"memory": memory}));

    // One more is kept beside the first.
    clock.advance(HOUR);
    assert_eq!(
        person.run(&["confirm", "1"]).ok(),
        "confirmed Memory 1: fact\n"
    );
    memory["confirmations"] = json!([
        {"at": hour_later, "author": "codex"},
        {"at": hour_later + 3_600_000, "author": null},
    ]);
    assert_eq!(person.json(&["show", "1"]), json!({"memories": [memory]}));
    assert_eq!(
        person.run(&["show", "1"]).ok(),
        "--- Memory 1  candidate\n\
         summary: fact\n\
         projects: forge\n\
         created: 2026-12-13T12:01:58Z\n\
         written: 2026-12-13T12:01:58Z\n\
         confirmed: 2026-12-13T13:01:58Z by codex\n\
         confirmed: 2026-12-13T14:01:58Z\n"
    );
}

#[test]
fn a_memory_is_stale_at_exactly_30_days() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &[]);
    add(&person, "fact", &[]).ok();
    clock.advance(ALMOST_30_DAYS);
    assert_eq!(state(&person), "unconfirmed");
    clock.advance(MILLISECOND);
    assert_eq!(state(&person), "stale");
}

#[test]
fn a_confirmation_restarts_the_30_days_and_staleness_wins_over_it() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &[]);
    add(&person, "fact", &[]).ok();
    clock.advance(ALMOST_30_DAYS);
    person.run(&["confirm", "1"]).ok();
    clock.advance(ALMOST_30_DAYS);
    assert_eq!(state(&person), "candidate");
    clock.advance(MILLISECOND);
    assert_eq!(state(&person), "stale");
    // Confirming a Stale one brings it back.
    person.run(&["confirm", "1"]).ok();
    assert_eq!(state(&person), "candidate");
}

#[test]
fn reading_a_memory_does_not_confirm_it() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &[]);
    add(&person, "fact", &[]).ok();
    clock.advance(HOUR);
    person.run(&["show", "1"]).ok();
    person.run(&["list"]).ok();
    assert_eq!(
        person.json(&["show", "1"])["memories"][0]["confirmations"],
        json!([])
    );
}

#[test]
fn a_refused_confirmation_changes_nothing() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    add(&person, "fact", &[]).ok();
    assert_eq!(
        person.run(&["confirm", "2"]).refused(1, "unknown-memory"),
        "there is no Memory 2. It may have been removed.\n"
    );
    person
        .run(&["confirm", "1", "--author", ""])
        .refused(1, "invalid-author");
    person
        .run(&["confirm", "1", "--author", &"é".repeat(101)])
        .refused(1, "invalid-author");
    for args in [&["confirm"][..], &["confirm", "1", "2"]] {
        person.run(args).refused(2, "usage");
    }
    assert_eq!(state(&person), "unconfirmed");
}

#[test]
fn the_list_shows_each_state_and_no_bodies() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge", "pixelgen"]);
    add(&person, "old", &[]).ok();
    clock.advance(DAYS_30);
    person
        .run(&[
            "add",
            "--summary",
            "café",
            "--project",
            "pixelgen",
            "--project",
            "forge",
            "--body",
            "detail",
            "--author",
            "claude",
        ])
        .ok();
    person.run(&["confirm", "2"]).ok();
    clock.advance(MILLISECOND);
    add(&person, "new", &[]).ok();
    let later = NOW + 30 * 24 * 3_600_000;
    assert_eq!(
        person.json(&["list"]),
        json!({"memories": [
            {
                "id": 3, "summary": "new", "has_body": false, "project_scope": [], "author": null,
                "state": "unconfirmed", "created": later + 1, "written": later + 1,
                "confirmations": [],
            },
            {
                "id": 2, "summary": "café", "has_body": true,
                "project_scope": ["forge", "pixelgen"], "author": "claude",
                "state": "candidate", "created": later, "written": later,
                "confirmations": [{"at": later, "author": null}],
            },
            {
                "id": 1, "summary": "old", "has_body": false, "project_scope": [], "author": null,
                "state": "stale", "created": NOW, "written": NOW, "confirmations": [],
            },
        ]})
    );
    assert_eq!(
        person.run(&["list"]).ok(),
        "\
ID  STATE        BODY  PROJECTS         SUMMARY
3   unconfirmed  no    (everywhere)     new
2   candidate    yes   forge, pixelgen  café
1   stale        no    (everywhere)     old
"
    );
}

#[test]
fn an_empty_list_says_whether_anything_is_kept() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    assert_eq!(person.json(&["list"]), json!({"memories": []}));
    assert_eq!(
        person.run(&["list"]).ok(),
        "no Memories are kept. Add one with forge-memory add.\n"
    );
    assert_eq!(
        person.run(&["list", "--state", "stale"]).ok(),
        "no Memories match.\n"
    );
}

/// The ids that `list` gives with these arguments, in its order.
#[track_caller]
fn listed(person: &Caller, args: &[&str]) -> Vec<i64> {
    let listed = person.json(&[&["list"], args].concat());
    let memories = listed["memories"].as_array().unwrap();
    memories
        .iter()
        .map(|memory| memory["id"].as_i64().unwrap())
        .collect()
}

#[test]
fn the_most_recently_written_or_confirmed_come_first() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &[]);
    for summary in ["1", "2", "3"] {
        clock.advance(MILLISECOND);
        add(&person, summary, &[]).ok();
    }
    assert_eq!(listed(&person, &[]), [3, 2, 1]);
    clock.advance(MILLISECOND);
    person.run(&["confirm", "1"]).ok();
    assert_eq!(listed(&person, &[]), [1, 3, 2]);
    // Of two from the same moment, the newer one.
    add(&person, "4", &[]).ok();
    assert_eq!(listed(&person, &[]), [4, 1, 3, 2]);
}

#[test]
fn the_list_is_filtered_by_project_state_and_text_together() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge", "pixelgen"]);
    let add = |summary: &str, body: &str, scope: &[&str]| {
        clock.advance(MILLISECOND);
        person
            .run(&[&["add", "--summary", summary, "--body", body], scope].concat())
            .ok();
    };
    let (forge, pixelgen) = (&["--project", "forge"][..], &["--project", "pixelgen"][..]);
    add("stale gates", "", forge);
    clock.advance(DAYS_30);
    add("Gates need PYTHON3", "", forge);
    add("Both", "run the gates", &[forge, pixelgen].concat());
    add("ÉCLAIR", "Straße", pixelgen);
    add("everywhere gates", "", &["--no-projects"]);
    person.run(&["confirm", "3"]).ok();
    assert_eq!(listed(&person, &[]), [5, 3, 4, 2, 1]);

    // Only a scope that names the Project, not one that is everywhere.
    assert_eq!(listed(&person, forge), [3, 2, 1]);
    assert_eq!(listed(&person, pixelgen), [3, 4]);
    assert_eq!(listed(&person, &["--no-projects"]), [5]);

    assert_eq!(listed(&person, &["--state", "stale"]), [1]);
    assert_eq!(listed(&person, &["--state", "candidate"]), [3]);
    assert_eq!(listed(&person, &["--state", "unconfirmed"]), [5, 4, 2]);

    // The Summary or the Body, whatever the case, beyond ASCII too.
    assert_eq!(listed(&person, &["--text", "GATES"]), [5, 3, 2, 1]);
    assert_eq!(listed(&person, &["--text", "python3"]), [2]);
    assert_eq!(listed(&person, &["--text", "éclair"]), [4]);
    assert_eq!(listed(&person, &["--text", "STRASSE"]), [4]);
    assert_eq!(listed(&person, &["--text", "g.tes"]), [] as [i64; 0]);

    let gates = [forge, &["--text", "gates", "--state", "unconfirmed"]].concat();
    assert_eq!(listed(&person, &gates), [2]);
    let nothing = ["--no-projects", "--state", "stale"];
    assert_eq!(listed(&person, &nothing), [] as [i64; 0]);
}

#[test]
fn a_filter_that_means_nothing_is_refused() {
    let (_world, person) = world_at(&TestClock::new(), &["forge"]);
    assert_eq!(
        person
            .run(&["list", "--project", "pixelgen"])
            .refused(1, "unknown-project"),
        "no Project pixelgen is registered in forge-memory.\n\
         hint: forge-memory project add pixelgen\n"
    );
    person
        .run(&["list", "--project", "a.b"])
        .refused(1, "invalid-id");
    for args in [
        &["list", "--project", "forge", "--no-projects"][..],
        &["list", "--project", "forge", "--project", "forge"],
        &["list", "--state", "old"],
        &["list", "1"],
    ] {
        person.run(args).refused(2, "usage");
    }
}

#[test]
fn memories_survive_a_restart() {
    let clock = TestClock::new();
    let (mut world, person) = world_at(&clock, &["forge"]);
    let scope = ["--project", "forge", "--author", "claude"];
    person
        .run(
            &[
                &["add", "--summary", "fact", "--body", "detail"],
                &scope[..],
            ]
            .concat(),
        )
        .ok();
    let confirmed = person.json(&["confirm", "1", "--author", "codex"]);
    world.stop();
    world.start_at(clock.clock());
    assert_eq!(
        person.json(&["show", "1"]),
        json!({"memories": [confirmed["memory"]]})
    );
}

#[test]
fn an_edit_of_the_text_prints_the_previous_memory_and_drops_its_confirmations() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge"]);
    person
        .run(&[
            "add",
            "--summary",
            "The gates need node",
            "--body",
            "# Why\n\n- stand-ins\n",
            "--project",
            "forge",
            "--author",
            "claude",
        ])
        .ok();
    clock.advance(HOUR);
    person.run(&["confirm", "1", "--author", "codex"]).ok();
    clock.advance(HOUR);
    let previous = json!({
        "id": 1,
        "summary": "The gates need node",
        "body": "# Why\n\n- stand-ins\n",
        "project_scope": ["forge"],
        "author": "claude",
        "state": "candidate",
        "created": NOW,
        "written": NOW,
        "confirmations": [{"at": NOW + 3_600_000, "author": "codex"}],
    });
    let memory = json!({
        "id": 1,
        "summary": "The gates need python3",
        "body": "# Why\n\n- stand-ins\n",
        "project_scope": ["forge"],
        "author": "gemini",
        "state": "unconfirmed",
        "created": NOW,
        "written": NOW + 7_200_000,
        "confirmations": [],
    });
    let edited = person.json(&[
        "edit",
        "1",
        "--summary",
        " The gates need python3 ",
        "--author",
        " gemini ",
    ]);
    assert_eq!(
        edited,
        json!({"memory": memory, "previous": previous, "changed": true})
    );
    assert_eq!(person.json(&["show", "1"]), json!({"memories": [memory]}));

    let shown = person.run(&["show", "1"]).ok();
    assert_eq!(
        person.run(&["edit", "1", "--no-body"]).ok(),
        format!("edited Memory 1. It was:\n{shown}")
    );
    let memory = &person.json(&["show", "1"])["memories"][0];
    assert_eq!(memory["body"], json!(null));
    // Whoever wrote the text before did not write this one.
    assert_eq!(memory["author"], json!(null));
}

#[test]
fn an_edit_of_the_scope_replaces_all_of_it_and_nothing_else() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge", "pixelgen", "life-engine"]);
    let scope = ["--project", "forge", "--author", "claude"];
    person
        .run(
            &[
                &["add", "--summary", "fact", "--body", "detail"],
                &scope[..],
            ]
            .concat(),
        )
        .ok();
    let mut memory = person.json(&["confirm", "1"])["memory"].clone();
    clock.advance(HOUR);
    for (args, scope) in [
        (
            &["--project", "pixelgen", "--project", "life-engine"][..],
            json!(["life-engine", "pixelgen"]),
        ),
        (&["--no-projects"], json!([])),
        (
            &["--project", "forge", "--project", "forge"],
            json!(["forge"]),
        ),
    ] {
        let previous = memory.clone();
        memory["project_scope"] = scope;
        assert_eq!(
            person.json(&[&["edit", "1"], args].concat()),
            json!({"memory": memory, "previous": previous, "changed": true})
        );
        assert_eq!(person.json(&["show", "1"]), json!({"memories": [memory]}));
    }
}

#[test]
fn an_edit_of_text_and_scope_changes_both() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge"]);
    add(&person, "fact", &["--author", "claude"]).ok();
    person.run(&["confirm", "1"]).ok();
    clock.advance(HOUR);
    let args = ["edit", "1", "--body", "-", "--project", "forge", "--json"];
    let edited: Value = serde_json::from_str(&person.run_input(&args, "\tnew\n").ok()).unwrap();
    assert_eq!(
        edited["memory"],
        json!({
            "id": 1, "summary": "fact", "body": "\tnew\n", "project_scope": ["forge"],
            "author": null, "state": "unconfirmed", "created": NOW, "written": NOW + 3_600_000,
            "confirmations": [],
        })
    );
}

#[test]
fn an_edit_to_a_blank_body_removes_it() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    let edit = ["edit", "1", "--json", "--body"];
    let [by_flag, by_input] = [(" \n", ""), ("-", "\n\t\n")];
    add(&person, "fact", &[]).ok();
    for (body, input) in [by_flag, by_input] {
        person.run(&["edit", "1", "--body", "detail"]).ok();
        let edited = person.run_input(&[&edit[..], &[body]].concat(), input).ok();
        let edited: Value = serde_json::from_str(&edited).unwrap();
        assert_eq!(edited["previous"]["body"], "detail");
        assert_eq!(edited["memory"]["body"], json!(null));
    }
}

/// The text is whose it was, so the scope is all that such an edit changes.
#[test]
fn an_author_counts_only_when_the_text_changes() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge"]);
    add(&person, "fact", &["--author", "claude"]).ok();
    person.run(&["confirm", "1"]).ok();
    clock.advance(HOUR);
    let same_text = ["edit", "1", "--summary", " fact ", "--author", "codex"];
    let edited = person.json(&[&same_text[..], &["--project", "forge"]].concat());
    assert_eq!(edited["changed"], true);
    let memory = &edited["memory"];
    assert_eq!(memory["project_scope"], json!(["forge"]));
    assert_eq!(memory["author"], "claude");
    assert_eq!(memory["written"], NOW);
    assert_eq!(
        memory["confirmations"],
        json!([{"at": NOW, "author": null}])
    );

    for args in [
        &["edit", "1", "--author", "codex"][..],
        &["edit", "1", "--author", "codex", "--project", "forge"],
        &["edit", "1", "--author", "codex", "--no-projects"],
    ] {
        person.run(args).refused(2, "usage");
    }
    person
        .run(&["edit", "1", "--no-body", "--author", ""])
        .refused(1, "invalid-author");
}

#[test]
fn an_edit_to_what_a_memory_already_is_changes_nothing() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge", "pixelgen"]);
    let scope = ["--project", "pixelgen", "--project", "forge"];
    let text = ["--summary", "fact", "--body", "detail"];
    person
        .run(&[&["add", "--author", "claude"], &text[..], &scope[..]].concat())
        .ok();
    let memory = person.json(&["confirm", "1"])["memory"].clone();
    clock.advance(HOUR);
    for args in [
        &text[..],
        &scope,
        &["--summary", "  fact "],
        &["--body", "detail", "--author", "codex"],
        &[&text[..], &scope, &["--author", "codex"]].concat(),
    ] {
        assert_eq!(
            person.json(&[&["edit", "1"], args].concat()),
            json!({"memory": memory, "previous": memory, "changed": false}),
            "{args:?}"
        );
    }
    let shown = person.run(&["show", "1"]).ok();
    assert_eq!(
        person.run(&["edit", "1", "--summary", "fact"]).ok(),
        format!("nothing changed in Memory 1. It is:\n{shown}")
    );
    assert_eq!(person.json(&["show", "1"]), json!({"memories": [memory]}));

    // No Body, to one that has none, is no change either.
    add(&person, "other", &[]).ok();
    for args in [&["--no-body"][..], &["--body", " \n"]] {
        assert_eq!(
            person.json(&[&["edit", "2"], args].concat())["changed"],
            false
        );
    }
}

#[test]
fn a_refused_edit_changes_nothing() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge"]);
    person
        .run(&["add", "--summary", "fact", "--project", "forge"])
        .ok();
    add(&person, "other", &[]).ok();
    clock.advance(HOUR);
    let before = person.json(&["show", "1"]);
    assert_eq!(
        person
            .run(&["edit", "3", "--no-projects"])
            .refused(1, "unknown-memory"),
        "there is no Memory 3. It may have been removed.\n"
    );
    // Each with something else that could be done.
    let new = ["edit", "1", "--summary", "new"];
    assert_eq!(
        person
            .run(&[&new[..], &["--project", "pixelgen", "--project", "forge"]].concat())
            .refused(1, "unknown-project"),
        "no Project pixelgen is registered in forge-memory.\n\
         hint: forge-memory project add pixelgen\n"
    );
    for (args, word) in [
        (&["--project", "a.b"][..], "invalid-id"),
        (&["--body", &"a".repeat(4097)], "invalid-body"),
        (&["--author", &"a".repeat(101)], "invalid-author"),
    ] {
        person.run(&[&new[..], args].concat()).refused(1, word);
    }
    for (summary, word) in [
        ("", "invalid-summary"),
        ("a\nb", "invalid-summary"),
        (&"é".repeat(201), "invalid-summary"),
        (" other ", "memory-exists"),
    ] {
        person
            .run(&["edit", "1", "--no-projects", "--summary", summary])
            .refused(1, word);
    }
    for args in [
        &["edit"][..],
        &["edit", "1"],
        &["edit", "--no-body"],
        &["edit", "1", "2", "--no-body"],
        &["edit", "1", "--body", "a", "--no-body"],
        &["edit", "1", "--project", "forge", "--no-projects"],
    ] {
        person.run(args).refused(2, "usage");
    }
    assert_eq!(person.json(&["show", "1"]), before);
}

#[test]
fn an_edit_takes_text_of_the_greatest_length() {
    let (_world, person) = world_at(&TestClock::new(), &[]);
    add(&person, "fact", &[]).ok();
    let (summary, body, author) = ("é".repeat(200), "é".repeat(2048), "é".repeat(100));
    let text = ["--summary", &summary, "--body", &body, "--author", &author];
    let edited = person.json(&[&["edit", "1"], &text[..]].concat());
    let memory = &edited["memory"];
    assert_eq!(
        [&memory["summary"], &memory["body"], &memory["author"]],
        [&summary, &body, &author]
    );
}

/// Runs the command that a refusal's hint names.
#[track_caller]
fn follow_hint(person: &Caller, refused: &str) {
    let (_, hint) = refused.trim_end().split_once("\nhint: ").unwrap();
    let args: Vec<&str> = hint.split(' ').collect();
    assert_eq!(args[0], "forge-memory", "{hint}");
    person.run(&args[1..]).ok();
}

/// An edit replaces the whole scope, so the hint names all of the new one.
#[test]
fn the_hint_for_an_existing_memory_adds_to_its_scope() {
    let (_world, person) = world_at(&TestClock::new(), &["a", "b", "c"]);
    let (a, b, c) = (["--project", "a"], ["--project", "b"], ["--project", "c"]);
    let retry = |scope: &[&str]| {
        person
            .run(&[&["add", "--summary", "fact"], scope].concat())
            .refused(1, "memory-exists")
    };
    let scope = || person.json(&["show", "1"])["memories"][0]["project_scope"].clone();
    person
        .run(&[&["add", "--summary", "fact"], &a[..], &b].concat())
        .ok();

    let refused = retry(&[c, b].concat());
    assert_eq!(
        refused,
        "Memory 1 already has this Summary. It applies to a, b; an edit of its Project Scope replaces all of it.\n\
         hint: forge-memory edit 1 --project a --project b --project c\n"
    );
    follow_hint(&person, &refused);
    assert_eq!(scope(), json!(["a", "b", "c"]));

    // Nothing is missing from it.
    let refused = retry(&c);
    assert!(
        refused.ends_with("\nhint: forge-memory show 1\n"),
        "{refused}"
    );
    follow_hint(&person, &refused);

    // Everywhere covers every Project it named.
    let refused = retry(&["--no-projects"]);
    assert!(
        refused.ends_with("\nhint: forge-memory edit 1 --no-projects\n"),
        "{refused}"
    );
    follow_hint(&person, &refused);
    assert_eq!(scope(), json!([]));

    // And naming one would narrow it.
    let refused = retry(&c);
    assert_eq!(
        refused,
        "Memory 1 already has this Summary. It applies everywhere; an edit of its Project Scope replaces all of it.\n\
         hint: forge-memory show 1\n"
    );

    // An edit that takes another's Summary is told the same, for the scope it would have.
    person
        .run(&[&["add", "--summary", "other"], &c[..]].concat())
        .ok();
    person.run(&[&["edit", "1"], &a[..]].concat()).ok();
    let refused = person
        .run(&["edit", "2", "--summary", "fact"])
        .refused(1, "memory-exists");
    assert!(
        refused.ends_with("\nhint: forge-memory edit 1 --project a --project c\n"),
        "{refused}"
    );
    let refused = person
        .run(&[&["edit", "2", "--summary", "fact"], &b[..]].concat())
        .refused(1, "memory-exists");
    assert!(
        refused.ends_with("\nhint: forge-memory edit 1 --project a --project b\n"),
        "{refused}"
    );
}

#[test]
fn new_text_restarts_the_30_days_and_a_new_scope_does_not() {
    let clock = TestClock::new();
    let (_world, person) = world_at(&clock, &["forge"]);
    add(&person, "fact", &[]).ok();
    clock.advance(ALMOST_30_DAYS);
    person.run(&["edit", "1", "--body", "detail"]).ok();
    clock.advance(ALMOST_30_DAYS);
    person.run(&["edit", "1", "--project", "forge"]).ok();
    assert_eq!(state(&person), "unconfirmed");
    clock.advance(MILLISECOND);
    assert_eq!(state(&person), "stale");
    // A Stale one stays so, until it is rewritten.
    let edited = person.json(&["edit", "1", "--no-projects"]);
    assert_eq!(edited["memory"]["state"], "stale");
    let edited = person.json(&["edit", "1", "--summary", "new"]);
    assert_eq!(edited["previous"]["state"], "stale");
    assert_eq!(edited["memory"]["state"], "unconfirmed");
}

#[test]
fn a_removed_memory_is_printed_whole_and_its_id_is_not_used_again() {
    let clock = TestClock::new();
    let (mut world, person) = world_at(&clock, &["forge"]);
    add(&person, "first", &[]).ok();
    person
        .run(&[
            "add",
            "--summary",
            "second",
            "--body",
            "detail\n",
            "--project",
            "forge",
            "--author",
            "claude",
        ])
        .ok();
    let second = person.json(&["confirm", "2", "--author", "codex"])["memory"].clone();
    assert_eq!(person.json(&["remove", "2"]), json!({"removed": second}));
    for command in ["show", "remove"] {
        assert_eq!(
            person.run(&[command, "2"]).refused(1, "unknown-memory"),
            "there is no Memory 2. It may have been removed.\n"
        );
    }
    let first = person.run(&["show", "1"]).ok();
    assert_eq!(
        person.run(&["remove", "1"]).ok(),
        format!("removed Memory 1. It was:\n{first}")
    );
    assert_eq!(listed(&person, &[]), [] as [i64; 0]);
    for args in [&["remove"][..], &["remove", "1", "2"]] {
        person.run(args).refused(2, "usage");
    }

    // Not even by the same text, after a restart.
    world.stop();
    world.start_at(clock.clock());
    let added: Value = serde_json::from_str(&add(&person, "second", &[]).ok()).unwrap();
    assert_eq!(added["memory"]["id"], 3);
    assert_eq!(added["memory"]["confirmations"], json!([]));
}

/// Every byte of every file in the daemon's directory, while the daemon runs.
fn stored(world: &World) -> Vec<u8> {
    let mut bytes = Vec::new();
    let mut directories = vec![world.daemon_directory()];
    while let Some(directory) = directories.pop() {
        for entry in std::fs::read_dir(directory).unwrap() {
            let entry = entry.unwrap();
            let kind = entry.file_type().unwrap();
            if kind.is_dir() {
                directories.push(entry.path());
            } else if kind.is_file() {
                bytes.extend(std::fs::read(entry.path()).unwrap());
            }
        }
    }
    bytes
}

/// Which of these texts some file of the live store holds.
fn kept<'a>(world: &World, texts: &'a [String]) -> Vec<&'a str> {
    let stored = stored(world);
    let held = |text: &&String| {
        stored
            .windows(text.len())
            .any(|bytes| bytes == text.as_bytes())
    };
    texts.iter().filter(held).map(String::as_str).collect()
}

/// Among other Memories, of sizes that make the database move text between its pages: it then leaves
/// copies behind that `secure_delete` alone does not overwrite.
#[test]
fn removed_and_replaced_text_is_in_no_file_of_the_live_store() {
    let mark = |number: usize, field: &str| format!("<{field}{number:02}>");
    let count = 20;
    for (summaries, bodies, longest) in [(118, 3901, 1500), (40, 414, 1500), (59, 2603, 700)] {
        let (world, person) = world_at(&TestClock::new(), &[]);
        for number in 0..count {
            let summary = mark(number, "s") + &"s".repeat(number * summaries % 190);
            let body = mark(number, "b") + &"b".repeat(number * bodies % longest);
            let author = mark(number, "a");
            add(&person, &summary, &["--body", &body, "--author", &author]).ok();
            let (id, author) = ((number + 1).to_string(), mark(number, "c"));
            person.run(&["confirm", &id, "--author", &author]).ok();
        }
        let mut gone = Vec::new();
        for step in 0..count {
            // Every one of them, in an order unlike the one they were added in.
            let number = step * 23 % count;
            let marks = ["s", "b", "a", "c"].map(|field| mark(number, field));
            assert_eq!(kept(&world, &marks), marks);
            let id = (number + 1).to_string();
            if step % 2 == 0 {
                let (summary, body) = (format!("new {number}"), "new ".repeat(number * 6));
                let text = ["--summary", &summary, "--body", &body];
                person.run(&[&["edit", &id], &text[..]].concat()).ok();
            } else {
                person.run(&["remove", &id]).ok();
            }
            gone.extend(marks);
            assert_eq!(kept(&world, &gone), [] as [&str; 0], "after step {step}");
        }
    }
}
