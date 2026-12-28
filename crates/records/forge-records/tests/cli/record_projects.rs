//! Changing a Record's Project Scope after it opens: `record project add` and `remove`, what they
//! answer, whom they leave alone, and every refusal.
use crate::support::{Board, Ran};
use serde_json::{Value, json};

impl Board {
    /// A board with the Projects `api` and `web`.
    fn of_two_projects() -> Self {
        let board = Self::new();
        board.json(&["project", "add", "web"]);
        board
    }

    fn open_work(&self, record_type: &str, extra: &[&str]) -> String {
        let open = ["record", "open", "--type", record_type, "--body", "Work"];
        self.open(&[&open[..], extra].concat())
    }

    #[track_caller]
    fn add_project(&self, record: &str, project: &str) -> Value {
        self.json(&["record", "project", "add", record, project])
    }

    #[track_caller]
    fn remove_project(&self, record: &str, project: &str) -> Value {
        self.json(&["record", "project", "remove", record, project])
    }

    /// Refuses the addition with `word`, having changed and logged nothing. Returns the message.
    #[track_caller]
    fn refuses_project(&self, record: &str, project: &str, word: &str) -> String {
        self.refuses_change("add", record, project, word)
    }

    /// Refuses the removal with `word`, having changed and logged nothing. Returns the message.
    #[track_caller]
    fn refuses_removal(&self, record: &str, project: &str, word: &str) -> String {
        self.refuses_change("remove", record, project, word)
    }

    #[track_caller]
    fn refuses_change(&self, verb: &str, record: &str, project: &str, word: &str) -> String {
        let before = (self.show(record), self.updates(record));
        let change = ["record", "project", verb, record, project];
        let message = Ran::from(self.forge(&change)).refused_json(1, word);
        assert_eq!((self.show(record), self.updates(record)), before);
        message
    }

    #[track_caller]
    fn has_scope(&self, record: &str, projects: &[&str]) {
        assert_eq!(self.show(record)["project_scope"], json!(projects));
    }
}

fn id(record: &str) -> u64 {
    record.parse().unwrap()
}

#[test]
fn a_started_map_gains_a_project_and_a_task_for_it() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &["--project", "api"]);
    board.start(&map);
    let earlier = board.open_work("grilling", &["--under", &map]);

    assert_eq!(
        board.add_project(&map, "web"),
        json!({"record": id(&map), "record_type": "wayfinder", "project_scope": ["api", "web"], "changed": true})
    );

    board.has_scope(&map, &["api", "web"]);
    let task = board.open_work("task", &["--under", &map, "--project", "web"]);
    board.has_scope(&task, &["web"]);
    let later = board.open_work("grilling", &["--under", &map]);
    board.has_scope(&later, &["api", "web"]);
    // Nothing cascades, and the child's own log says so too.
    board.has_scope(&earlier, &["api"]);
    assert_eq!(board.updates(&earlier).len(), 2);
    board.stop();
}

#[test]
fn a_task_waits_for_an_earlier_grilling_once_both_gain_its_project() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &["--project", "api"]);
    let grilling = board.open_work("grilling", &["--under", &map]);

    let message = board.refuses_project(&grilling, "web", "scope-mismatch");
    assert!(message.contains(&format!("wayfinder {map}")), "{message}");
    assert!(
        message.ends_with(&format!("first add web to Record {map}")),
        "{message}"
    );

    board.add_project(&map, "web");
    let task = board.open_work("task", &["--under", &map, "--project", "web"]);
    let wait = [
        "record",
        "relate",
        &task,
        "--kind",
        "waits-for",
        "--to",
        &grilling,
    ];
    Ran::from(board.forge(&wait)).refused_json(1, "scope-mismatch");
    board.add_project(&grilling, "web");
    board.relate(&task, &grilling);
    board.stop();
}

#[test]
fn listings_and_the_update_log_follow_the_new_scope() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &["--project", "api"]);
    let ids = |args: &[&str]| -> Vec<Value> {
        let listed = board.json(&[args, &["--project", "web"]].concat());
        let records = listed["records"].as_array().unwrap().iter();
        records
            .map(|entry| entry.get("record").unwrap_or(entry)["id"].clone())
            .collect()
    };
    let (list, ready) = (&["record", "list"][..], &["ready", "--planning"][..]);
    assert!(ids(list).is_empty() && ids(ready).is_empty());

    let add = ["record", "project", "add", &map, "web"];
    assert_eq!(
        Ran::from(board.human(&add)).ok(),
        format!("Added web to wayfinder {map}; its Projects are api, web\n")
    );

    assert_eq!(ids(list), [id(&map)]);
    assert_eq!(ids(ready), [id(&map)]);
    let updates = board.updates(&map);
    assert_eq!(updates.len(), 2);
    assert_eq!(
        [&updates[0]["kind"], &updates[0]["project_id"]],
        ["project-added", "web"]
    );
    let printed = Ran::from(board.human(&["record", "updates", &map])).ok();
    let newest = printed.lines().next().unwrap();
    assert!(newest.ends_with(" project-added Project web"), "{printed}");
    board.stop();
}

#[test]
fn adding_a_project_again_changes_and_logs_nothing() {
    let board = Board::of_two_projects();
    // A Task that holds its one Project: the repeat comes before the Project Count.
    let task = board.task("Work");
    assert_eq!(
        board.add_project(&task, "api"),
        json!({"record": id(&task), "record_type": "task", "project_scope": ["api"], "changed": false})
    );
    let again = ["record", "project", "add", &task, "api"];
    assert_eq!(
        Ran::from(board.human(&again)).ok(),
        format!("task {task} already has api; nothing changed. Its Projects are api\n")
    );
    assert_eq!(board.updates(&task).len(), 1);
    board.stop();
}

/// However many callers add the same Project at once, one of them changes the scope.
#[test]
fn simultaneous_additions_of_one_project_change_the_scope_once() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &["--project", "api"]);
    let answers: Vec<Value> = std::thread::scope(|threads| {
        let adding: Vec<_> = (0..6)
            .map(|_| threads.spawn(|| board.add_project(&map, "web")))
            .collect();
        adding.into_iter().map(|one| one.join().unwrap()).collect()
    });
    let changed = answers.iter().filter(|answer| answer["changed"] == true);
    assert_eq!(changed.count(), 1);
    assert!(
        answers
            .iter()
            .all(|answer| answer["project_scope"] == json!(["api", "web"]))
    );
    assert_eq!(board.updates(&map).len(), 2);
    board.stop();
}

#[test]
fn an_unknown_record_or_project_is_refused() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &["--project", "api"]);

    let add = ["record", "project", "add", "99", "web"];
    let message = Ran::from(board.forge(&add)).refused_json(1, "record-not-found");
    assert!(message.contains("99"), "{message}");
    let message = board.refuses_project(&map, "wbe", "project-not-found");
    assert!(message.contains("wbe"), "{message}");
    let message = board.refuses_project(&map, "factory/web", "invalid-id");
    assert!(message.contains("factory/web"), "{message}");
    board.stop();
}

#[test]
fn a_done_record_takes_no_project_until_it_is_reopened() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &["--project", "api"]);
    board.json(&["record", "done", &map, "--message", "Not needed"]);

    // Even one it holds, which would change nothing.
    for project in ["web", "api"] {
        let message = board.refuses_project(&map, project, "record-done");
        assert!(message.contains("reopen"), "{message}");
    }
    let add = ["record", "project", "add", &map, "web"];
    let said = Ran::from(board.human(&add)).refused(1, "record-done");
    assert!(
        said.contains(&format!("hint: forge-records record reopen {map}")),
        "{said}"
    );

    board.json(&["record", "reopen", &map, "--message", "It needs web too"]);
    board.add_project(&map, "web");
    board.has_scope(&map, &["api", "web"]);
    board.stop();
}

#[test]
fn a_projectless_record_stays_projectless() {
    let board = Board::of_two_projects();
    for record_type in ["wayfinder", "task", "initiative", "generic"] {
        let record = board.open_work(record_type, &["--no-projects"]);
        let message = board.refuses_project(&record, "api", "record-projectless");
        assert!(message.contains(&format!("Record {record}")), "{message}");
    }
    board.stop();
}

#[test]
fn a_type_keeps_its_project_count() {
    let board = Board::of_two_projects();
    let message = board.refuses_project(&board.task("Work"), "web", "project-count");
    assert!(message.contains("at most one Project"), "{message}");
    let message = board.refuses_project(&board.spec("Plan"), "web", "project-count");
    assert!(message.contains("exactly one Project"), "{message}");

    for record_type in ["initiative", "generic"] {
        let record = board.open_work(record_type, &["--project", "api"]);
        board.add_project(&record, "web");
        board.has_scope(&record, &["api", "web"]);
    }
    board.stop();
}

/// Types of a board's own, whose Records may wait for one another within their Projects.
const JOBS: &str = r#"
scheme = "default"

[types.job]
projects = "any"

[types.fix]
projects = "one"

[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "job", to = "job" }]

[kinds.waits-for]
behaviour = "prerequisite"
pairs = [
  { from = "job", to = "job", scope = "within" },
  { from = "job", to = "fix" },
]

[kinds.about]
behaviour = "origin"
pairs = [{ from = "*", to = "*" }]
"#;

#[test]
fn records_on_older_and_later_scheme_versions_gain_projects_by_their_own_rules() {
    let board = Board::of_two_projects();
    let old = board.open_work("wayfinder", &["--project", "api"]);
    assert_eq!(board.register(JOBS), 2);

    // The current version no longer declares this Record's type.
    board.add_project(&old, "web");
    board.has_scope(&old, &["api", "web"]);

    let job = board.open_work("job", &["--project", "api"]);
    board.add_project(&job, "web");
    board.has_scope(&job, &["api", "web"]);
    let fix = board.open_work("fix", &["--project", "api"]);
    let message = board.refuses_project(&fix, "web", "project-count");
    assert!(message.contains("default@2"), "{message}");
    board.stop();
}

#[test]
fn a_prerequisite_keeps_a_project_out_only_through_a_within_pair() {
    let board = Board::of_two_projects();
    board.register(JOBS);
    let job = |scope: &[&str]| board.open_work("job", scope);
    let (first, waiting) = (job(&["--project", "api"]), job(&["--project", "api"]));
    let fix = board.open_work("fix", &["--project", "api"]);
    board.relate(&waiting, &first);
    // Neither a pair of any scope nor provenance asks anything of the Projects.
    board.relate(&waiting, &fix);
    board.json(&[
        "record", "relate", &waiting, "--kind", "about", "--to", &fix,
    ]);
    // The rule holds whatever the statuses.
    board.json(&["record", "done", &first, "--message", "Done"]);
    board.json(&["record", "done", &fix, "--message", "Done"]);
    board.start(&waiting);

    let message = board.refuses_project(&waiting, "web", "scope-mismatch");
    assert!(
        message.starts_with(&format!("job {first} lacks web")),
        "{message}"
    );
    assert!(
        message.ends_with(&format!(
            "first reopen Record {first}, then add web to Record {first}"
        )),
        "{message}"
    );

    // The Record waited for may grow by itself, and then the waiting one may follow.
    board.json(&["record", "reopen", &first, "--message", "It needs web too"]);
    board.add_project(&first, "web");
    board.has_scope(&waiting, &["api"]);
    board.add_project(&waiting, "web");
    board.stop();
}

/// Advice that can never work would send the caller from one refusal to the next.
#[test]
fn a_project_that_a_parent_can_never_take_needs_another_record() {
    let board = Board::of_two_projects();
    let task = board.task("Work");
    let note = board.open_work("generic", &["--under", &task]);
    let detail = board.open_work("generic", &["--under", &note]);

    let expected = format!(
        "task {task} takes at most one Project and has one; open another Record for work in web"
    );
    let message = board.refuses_project(&note, "web", "scope-mismatch");
    assert!(message.ends_with(&expected), "{message}");
    // The note itself could hold it, if its own parent could.
    let message = board.refuses_project(&detail, "web", "scope-mismatch");
    assert!(
        message.starts_with(&format!("generic {note} lacks web")),
        "{message}"
    );
    assert!(message.ends_with(&expected), "{message}");

    // Reopening a Done one would not help, so nothing says to.
    board.register(&JOBS.replace(r#"to = "fix" }"#, r#"to = "fix", scope = "within" }"#));
    let fix = board.open_work("fix", &["--project", "api"]);
    let job = board.open_work("job", &["--project", "api"]);
    board.relate(&job, &fix);
    board.json(&["record", "done", &fix, "--message", "Done"]);
    let message = board.refuses_project(&job, "web", "scope-mismatch");
    assert!(
        message.ends_with(&format!(
            "; fix {fix} takes exactly one Project and has one; open another Record for work in web"
        )),
        "{message}"
    );
    board.stop();
}

#[test]
fn a_refused_addition_lists_every_step_that_must_come_first() {
    let board = Board::of_two_projects();
    board.register(JOBS);
    let parent = board.open_work("job", &["--project", "api"]);
    let first = board.open_work("job", &["--under", &parent]);
    let waiting = board.open_work("job", &["--project", "api"]);
    board.relate(&waiting, &first);
    for record in [&first, &parent] {
        board.json(&["record", "done", record, "--message", "Done"]);
    }

    let message = board.refuses_project(&waiting, "web", "scope-mismatch");
    assert!(
        message.ends_with(&format!(
            "first reopen Record {parent}, then add web to Record {parent}, \
             then reopen Record {first}, then add web to Record {first}"
        )),
        "{message}"
    );

    for record in [&parent, &first] {
        board.json(&["record", "reopen", record, "--message", "It needs web too"]);
        board.add_project(record, "web");
    }
    board.add_project(&waiting, "web");

    // A parent that has the Project already, but is Done, keeps its child from being reopened.
    let parent = board.open_work("job", &BOTH);
    let first = board.open_work("job", &["--under", &parent, "--project", "api"]);
    let waiting = board.open_work("job", &["--project", "api"]);
    board.relate(&waiting, &first);
    for record in [&first, &parent] {
        board.json(&["record", "done", record, "--message", "Done"]);
    }
    let message = board.refuses_project(&waiting, "web", "scope-mismatch");
    assert!(
        message.ends_with(&format!(
            "first reopen Record {parent}, then reopen Record {first}, \
             then add web to Record {first}"
        )),
        "{message}"
    );
    board.stop();
}

#[test]
fn a_refused_addition_names_each_record_that_must_gain_the_project_once() {
    let board = Board::of_two_projects();
    board.register(JOBS);
    let parent = board.open_work("job", &["--project", "api"]);
    let first = board.open_work("job", &["--under", &parent]);
    let second = board.open_work("job", &["--project", "api"]);
    let waiting = board.open_work("job", &["--under", &parent]);
    board.relate(&waiting, &first);
    board.relate(&waiting, &second);

    let message = board.refuses_project(&waiting, "web", "scope-mismatch");
    let (_, steps) = message.split_once("; first ").unwrap();
    let mut steps: Vec<&str> = steps.split(", then ").collect();
    let step = |record: &str| format!("add web to Record {record}");
    let place = |record: &str| steps.iter().position(|one| *one == step(record));
    assert!(place(&parent) < place(&first), "{message}");
    steps.sort_unstable();
    assert_eq!(steps, [step(&parent), step(&first), step(&second)]);

    for record in [&parent, &first, &second, &waiting] {
        board.add_project(record, "web");
    }
    board.stop();
}

/// A parent that waits for its own child within its Projects: each must have a Project first.
#[test]
fn records_that_keep_each_others_projects_never_gain_one() {
    let board = Board::of_two_projects();
    board.register(JOBS);
    let parent = board.open_work("job", &["--project", "api"]);
    let child = board.open_work("job", &["--under", &parent]);
    board.relate(&parent, &child);
    for record in [&parent, &child] {
        let message = board.refuses_project(record, "web", "scope-mismatch");
        assert!(
            message.ends_with(
                "; Records that depend on one another cannot gain web one at a time; \
                 open another Record for work in web"
            ),
            "{message}"
        );
    }
    board.stop();
}

/// As when they were linked, the later of the two Records' versions decides.
#[test]
fn a_link_between_scheme_versions_keeps_to_the_rule_of_the_later_one() {
    let board = Board::of_two_projects();
    let job = || board.open_work("job", &["--project", "api"]);
    let anywhere = JOBS.replace(r#", scope = "within""#, "");
    board.register(&anywhere);
    let on_2 = job();
    board.register(JOBS);
    let (first_on_3, on_3) = (job(), job());
    board.register(&anywhere);
    let on_4 = job();

    // Version 2 alone would let it in, and version 3 alone would keep it out.
    board.relate(&on_2, &first_on_3);
    let message = board.refuses_project(&on_2, "web", "scope-mismatch");
    assert!(message.contains(&format!("job {first_on_3}")), "{message}");
    board.relate(&on_3, &on_4);
    board.add_project(&on_3, "web");
    board.stop();
}

const BOTH: [&str; 4] = ["--project", "api", "--project", "web"];

#[test]
fn a_project_added_by_mistake_leaves_the_record_and_then_the_board() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &["--project", "api"]);
    board.start(&map);
    board.add_project(&map, "web");
    let unregister = ["project", "remove", "web"];
    Ran::from(board.forge(&unregister)).refused_json(1, "project-in-use");

    assert_eq!(
        board.remove_project(&map, "web"),
        json!({"record": id(&map), "record_type": "wayfinder", "project_scope": ["api"], "changed": true})
    );

    board.has_scope(&map, &["api"]);
    let listed = |command: &[&str]| {
        let answer = board.json(&[command, &["--project", "web"]].concat());
        answer["records"].as_array().unwrap().len()
    };
    assert_eq!(listed(&["record", "list"]), 0);
    let updates = board.updates(&map);
    assert_eq!(
        [&updates[0]["kind"], &updates[0]["project_id"]],
        ["project-removed", "web"]
    );
    board.json(&unregister);
    // The log keeps the id of a Project the board no longer has.
    assert_eq!(board.updates(&map), updates);
    let printed = Ran::from(board.human(&["record", "updates", &map])).ok();
    let newest = printed.lines().next().unwrap();
    assert!(
        newest.ends_with(" project-removed Project web"),
        "{printed}"
    );
    board.stop();
}

#[test]
fn a_removal_says_what_the_record_still_concerns() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &BOTH);
    let remove = ["record", "project", "remove", &map, "api"];
    assert_eq!(
        Ran::from(board.human(&remove)).ok(),
        format!("Removed api from wayfinder {map}; its Projects are web\n")
    );
    // Unlike an addition, a repeat is refused: the Record no longer has it.
    board.refuses_removal(&map, "api", "project-not-in-scope");
    board.stop();
}

#[test]
fn a_project_stays_while_a_child_has_it() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &BOTH);
    let grilling = board.open_work("grilling", &["--under", &map]);
    let message = board.refuses_removal(&map, "web", "scope-mismatch");
    assert!(
        message.starts_with(&format!("grilling {grilling} has web")),
        "{message}"
    );
    board.remove_project(&grilling, "web");
    board.remove_project(&map, "web");

    // A Done child counts too: the map shows every Project its work involved.
    board.add_project(&map, "web");
    let task = board.open_work("task", &["--under", &map, "--project", "web"]);
    board.json(&["record", "done", &task, "--message", "Done"]);
    let message = board.refuses_removal(&map, "web", "scope-mismatch");
    assert!(
        message.starts_with(&format!("task {task} has web")),
        "{message}"
    );
    // Each child holds only its own Projects there.
    let message = board.refuses_removal(&map, "api", "scope-mismatch");
    assert!(
        message.starts_with(&format!("grilling {grilling} has api")),
        "{message}"
    );
    board.stop();
}

#[test]
fn a_project_stays_while_a_record_waiting_within_it_has_it() {
    let board = Board::of_two_projects();
    board.register(JOBS);
    let job = || board.open_work("job", &BOTH);
    let (first, waiting, source) = (job(), job(), job());
    board.relate(&waiting, &first);
    board.json(&[
        "record", "relate", &waiting, "--kind", "about", "--to", &source,
    ]);
    // Provenance asks nothing of the Projects.
    board.remove_project(&source, "web");

    let held = |status: &str| {
        let message = board.refuses_removal(&first, "web", "scope-mismatch");
        assert!(
            message.starts_with(&format!("job {waiting} has web")),
            "{status}: {message}"
        );
    };
    held("open");
    board.json(&["record", "done", &waiting, "--message", "Skipped"]);
    held("done");

    board.json(&["record", "reopen", &waiting, "--message", "Only api"]);
    board.remove_project(&waiting, "web");
    board.has_scope(&first, &["api", "web"]);
    board.remove_project(&first, "web");
    board.stop();
}

/// As when they were linked, the later of the two Records' versions decides.
#[test]
fn a_waiting_record_on_another_scheme_version_holds_a_project_by_the_later_one() {
    let board = Board::of_two_projects();
    let job = || board.open_work("job", &BOTH);
    let anywhere = JOBS.replace(r#", scope = "within""#, "");
    board.register(&anywhere);
    let on_2 = job();
    board.register(JOBS);
    let (waiting_on_3, first_on_3) = (job(), job());
    board.register(&anywhere);
    let on_4 = job();

    // Version 2 alone would let it go, and version 3 alone would keep it.
    board.relate(&waiting_on_3, &on_2);
    let message = board.refuses_removal(&on_2, "web", "scope-mismatch");
    assert!(
        message.contains(&format!("job {waiting_on_3}")),
        "{message}"
    );
    board.relate(&on_4, &first_on_3);
    board.remove_project(&first_on_3, "web");
    board.stop();
}

#[test]
fn every_type_of_several_projects_loses_one_but_never_the_last() {
    let board = Board::of_two_projects();
    let old = board.open_work("wayfinder", &BOTH);
    for record_type in ["initiative", "generic"] {
        let record = board.open_work(record_type, &BOTH);
        board.remove_project(&record, "api");
        board.has_scope(&record, &["web"]);
    }
    let task = board.task("Work");
    let message = board.refuses_removal(&task, "api", "last-project");
    assert!(message.contains(&format!("Record {task}")), "{message}");
    // Belonging to an Initiative doesn't tie its Projects to the member's.
    let initiative = board.open_work("initiative", &BOTH);
    board.json(&[
        "record",
        "relate",
        &old,
        "--kind",
        "part-of",
        "--to",
        &initiative,
    ]);
    board.remove_project(&initiative, "web");

    // A Record pinned to a version that is no longer current, and one of a type of the board's own.
    board.register(JOBS);
    for record in [old, board.open_work("job", &BOTH)] {
        board.remove_project(&record, "web");
        board.refuses_removal(&record, "api", "last-project");
    }
    board.stop();
}

#[test]
fn a_removal_of_what_is_not_there_is_refused() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &["--project", "api"]);
    let bare = board.open_work("wayfinder", &["--no-projects"]);

    let remove = ["record", "project", "remove", "99", "web"];
    let message = Ran::from(board.forge(&remove)).refused_json(1, "record-not-found");
    assert!(message.contains("99"), "{message}");
    let message = board.refuses_removal(&map, "wbe", "project-not-found");
    assert!(message.contains("wbe"), "{message}");
    let message = board.refuses_removal(&map, "factory/web", "invalid-id");
    assert!(message.contains("factory/web"), "{message}");
    for record in [&map, &bare] {
        let message = board.refuses_removal(record, "web", "project-not-in-scope");
        assert!(
            message.contains(&format!("Record {record}")) && message.contains("web"),
            "{message}"
        );
    }
    board.stop();
}

#[test]
fn a_done_record_is_reopened_to_lose_a_project_and_finished_again() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &BOTH);
    board.json(&["record", "done", &map, "--message", "Finished"]);
    let message = board.refuses_removal(&map, "web", "record-done");
    assert!(message.contains("reopen"), "{message}");
    let remove = ["record", "project", "remove", &map, "web"];
    let said = Ran::from(board.human(&remove)).refused(1, "record-done");
    assert!(
        said.contains(&format!("hint: forge-records record reopen {map}")),
        "{said}"
    );

    board.json(&["record", "reopen", &map, "--message", "It never needed web"]);
    board.remove_project(&map, "web");
    board.json(&["record", "done", &map, "--message", "Finished"]);
    let shown = board.show(&map);
    assert_eq!(shown["status"], "done");
    assert_eq!(shown["project_scope"], json!(["api"]));
    board.stop();
}

/// Of two callers who each remove one of the last two Projects, one finds it is the last.
#[test]
fn simultaneous_removals_never_empty_a_scope() {
    let board = Board::of_two_projects();
    let map = board.open_work("wayfinder", &BOTH);
    let ran: Vec<_> = std::thread::scope(|threads| {
        let removing = ["api", "web"].map(|project| {
            let (board, map) = (&board, &map);
            threads.spawn(move || {
                Ran::from(board.forge(&["record", "project", "remove", map, project]))
            })
        });
        removing
            .into_iter()
            .map(|one| one.join().unwrap())
            .collect()
    });
    let (removed, refused): (Vec<_>, Vec<_>) = ran.into_iter().partition(|one| one.code == 0);
    assert_eq!((removed.len(), refused.len()), (1, 1));
    for one in refused {
        one.refused_json(1, "last-project");
    }
    let scope = board.show(&map)["project_scope"].clone();
    assert_eq!(scope.as_array().unwrap().len(), 1);
    assert_eq!(board.updates(&map).len(), 2);
    board.stop();
}
