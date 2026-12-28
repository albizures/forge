//! Checkout: `checkout set` and `checkout clear` in any existing folder, the rules the daemon keeps, the Update Log entries, and how `show` reports a Checkout.
use crate::support::{Caller, World, arg};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink, path::PathBuf};

/// A board with a Task, a folder `a` and a caller.
struct Checkouts {
    world: World,
    caller: Caller,
    task: String,
}

impl Checkouts {
    fn new() -> Self {
        let world = World::new();
        let caller = world.person().in_directory(world.root());
        fs::create_dir(world.root().join("a")).unwrap();
        let mut checkouts = Self {
            world,
            caller,
            task: String::new(),
        };
        checkouts.task = checkouts.open("task");
        checkouts
    }

    /// A new folder under the root, with its parents.
    fn folder(&self, path: &str) -> PathBuf {
        let folder = self.world.root().join(path);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Opens a Record of this type, returning its id.
    // Changed: every type opens with `record open --type`.
    fn open(&self, record_type: &str) -> String {
        let scope: &[&str] = if record_type == "spec" {
            self.caller.json(&["project", "add", "x"]);
            &["--project", "x"]
        } else {
            &["--no-projects"]
        };
        let args = [
            &["record", "open", "--type", record_type, "--body", "Work"],
            scope,
        ]
        .concat();
        self.caller.json(&args)["id"].as_u64().unwrap().to_string()
    }

    fn show(&self, record: &str) -> Value {
        self.caller.json(&["record", "show", record])
    }

    /// The Task's Update Log entries of kind `checkout`, newest first.
    fn entries(&self, record: &str) -> Vec<Value> {
        self.caller.json(&["record", "updates", record])["updates"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|update| update["kind"] == "checkout")
            .cloned()
            .collect()
    }
}

#[test]
fn set_records_the_canonical_path_defaulting_to_the_cwd() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    let folder = checkouts.folder("a/work");

    // The current directory by default.
    let inside = checkouts.caller.clone().in_directory(&folder);
    // Changed: a Checkout names its Record, whatever its type.
    assert_eq!(
        inside.json(&["checkout", "set", task, "--machine", "laptop"]),
        json!({
            "record": task.parse::<u64>().unwrap(),
            "record_type": "task",
            "checkout": {"machine": "laptop", "path": folder},
            "changed": true,
        })
    );
    assert_eq!(
        checkouts.show(task)["checkout"],
        json!({"machine": "laptop", "path": folder})
    );
}

#[test]
fn set_resolves_a_relative_or_symlinked_path_and_refuses_a_missing_or_non_directory_one() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    let target = checkouts.folder("a/one/target");

    // A relative path is taken from the current directory.
    let inside = checkouts
        .caller
        .clone()
        .in_directory(checkouts.world.root().join("a"));
    assert_eq!(
        inside.json(&["checkout", "set", task, "one/target", "--machine", "m"])["checkout"]["path"],
        json!(target)
    );

    // A symlink resolves to its target.
    let alias = checkouts.world.root().join("alias");
    symlink(&target, &alias).unwrap();
    let other = checkouts.open("task");
    assert_eq!(
        checkouts
            .caller
            .json(&["checkout", "set", &other, arg(&alias), "--machine", "m"])["checkout"]["path"],
        json!(target)
    );

    let file = target.join("file");
    fs::write(&file, "").unwrap();
    for refused in [target.join("missing"), file] {
        let message = checkouts
            .caller
            .run(&["checkout", "set", task, arg(&refused), "--machine", "m"])
            .refused(1, "invalid-folder");
        assert!(message.contains("target"), "{message}");
    }
    assert_eq!(
        checkouts.show(task)["checkout"],
        json!({"machine": "m", "path": target})
    );
}

#[test]
fn machine_overrides_the_default_which_is_the_lowercased_short_host_name() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    let folder = checkouts.world.root().join("a");

    let machine = checkouts
        .caller
        .json(&["checkout", "set", task, arg(&folder)])["checkout"]["machine"]
        .as_str()
        .unwrap()
        .to_owned();
    assert!(!machine.trim().is_empty(), "{machine:?}");
    assert!(!machine.contains('.'), "{machine:?}");
    assert_eq!(machine, machine.to_lowercase());

    // `--machine` is opaque: kept as typed, never lowercased or shortened.
    let named = checkouts.caller.json(&[
        "checkout",
        "set",
        task,
        arg(&folder),
        "--machine",
        "Build.Box",
        "--replace",
    ]);
    assert_eq!(named["checkout"]["machine"], "Build.Box");
    for blank in ["", " "] {
        let message = checkouts
            .caller
            .run(&[
                "checkout",
                "set",
                task,
                arg(&folder),
                "--machine",
                blank,
                "--replace",
            ])
            .refused(1, "invalid-machine");
        assert!(message.contains("--machine <name>"), "{message}");
    }
}

#[test]
fn a_leftover_marker_changes_nothing_about_a_checkout() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    for (name, marker) in [("linked", "workspace = \"b\"\n"), ("broken", "nonsense")] {
        let folder = checkouts.folder(name);
        fs::write(folder.join(".forge-records"), marker).unwrap();
        let set = checkouts
            .caller
            .json(&["checkout", "set", task, arg(&folder), "--replace"]);
        assert_eq!(set["checkout"]["path"], json!(folder));
    }
}

// Changed: Checkout is a Capability, so a type without it is refused with `capability-not-enabled`,
// naming the type and its Scheme Version.
#[test]
fn only_a_task_holds_a_checkout() {
    let checkouts = Checkouts::new();
    let folder = checkouts.world.root().join("a");
    let wayfinder = checkouts.open("wayfinder");
    let grilling = checkouts.caller.json(&[
        "record", "open", "--type", "grilling", "--body", "Ask", "--under", &wayfinder,
    ])["id"]
        .to_string();
    for (record_type, record) in [
        ("spec", checkouts.open("spec")),
        ("wayfinder", wayfinder),
        ("grilling", grilling),
        ("initiative", checkouts.open("initiative")),
        ("generic", checkouts.open("generic")),
    ] {
        let message = checkouts
            .caller
            .run(&["checkout", "set", &record, arg(&folder), "--machine", "m"])
            .refused(1, "capability-not-enabled");
        assert!(
            message.starts_with(&format!("a {record_type} on default@1 has no Checkout")),
            "{message}"
        );
        checkouts
            .caller
            .run(&["checkout", "clear", &record, "--json"])
            .refused_json(1, "capability-not-enabled");
        assert_eq!(checkouts.show(&record)["checkout"], Value::Null);
    }
    checkouts
        .caller
        .run(&["checkout", "clear", "999"])
        .refused(1, "record-not-found");
}

#[test]
fn the_same_value_is_a_no_op_and_a_different_one_needs_replace() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    let first = checkouts.folder("a/first");
    let second = checkouts.folder("a/second");
    let set = |path: &PathBuf, machine: &str, extra: &[&str]| {
        checkouts.caller.run(
            &[
                &["checkout", "set", task, arg(path), "--machine", machine][..],
                extra,
            ]
            .concat(),
        )
    };
    // Changed: the messages name the Record by its type and number.
    assert_eq!(
        set(&first, "m", &[]).ok(),
        format!("task {task} Checkout m {}\n", first.display())
    );
    assert_eq!(
        set(&first, "m", &[]).ok(),
        format!("task {task} already has Checkout m {}\n", first.display())
    );
    // `--replace` with the same value changes nothing either.
    let again: Value =
        serde_json::from_str(&set(&first, "m", &["--replace", "--json"]).ok()).unwrap();
    assert_eq!(again["changed"], false);

    for (path, machine) in [(&second, "m"), (&first, "other")] {
        let message = set(path, machine, &[]).refused(1, "checkout-exists");
        assert!(
            message.contains(&format!("m {}", first.display())),
            "{message}"
        );
        assert!(message.contains("--replace"), "{message}");
    }
    assert_eq!(
        checkouts.show(task)["checkout"],
        json!({"machine": "m", "path": first})
    );
    set(&second, "other", &["--replace"]).ok();
    assert_eq!(
        checkouts.show(task)["checkout"],
        json!({"machine": "other", "path": second})
    );

    assert_eq!(
        checkouts.caller.run(&["checkout", "clear", task]).ok(),
        format!("Cleared task {task}'s Checkout\n")
    );
    assert_eq!(checkouts.show(task)["checkout"], Value::Null);
    assert_eq!(
        checkouts.caller.json(&["checkout", "clear", task]),
        json!({
            "record": task.parse::<u64>().unwrap(),
            "record_type": "task",
            "checkout": null,
            "changed": false,
        })
    );
    assert_eq!(
        checkouts.caller.run(&["checkout", "clear", task]).ok(),
        format!("task {task} has no Checkout\n")
    );
}

#[test]
fn done_freezes_the_checkout_and_reopening_makes_it_editable() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    let first = checkouts.folder("a/first");
    let second = checkouts.folder("a/second");
    let caller = &checkouts.caller;
    caller.json(&["checkout", "set", task, arg(&first), "--machine", "m"]);
    caller.json(&["record", "start", task]);
    caller.json(&["checkout", "set", task, arg(&first), "--machine", "m"]);
    caller.json(&["record", "done", task]);
    let kept = json!({"machine": "m", "path": first});
    assert_eq!(checkouts.show(task)["checkout"], kept);

    for args in [
        vec!["checkout", "set", task, arg(&first), "--machine", "m"],
        vec![
            "checkout",
            "set",
            task,
            arg(&second),
            "--machine",
            "m",
            "--replace",
        ],
        vec!["checkout", "clear", task],
    ] {
        let message = caller.run(&args).refused(1, "record-done");
        assert!(
            message.contains(&format!("hint: forge-records record reopen {task}")),
            "{message}"
        );
    }
    assert_eq!(checkouts.show(task)["checkout"], kept);

    caller.json(&["record", "reopen", task, "--message", "More"]);
    assert_eq!(checkouts.show(task)["checkout"], kept);
    caller.json(&[
        "checkout",
        "set",
        task,
        arg(&second),
        "--machine",
        "m",
        "--replace",
    ]);
    caller.json(&["checkout", "clear", task]);
    assert_eq!(checkouts.show(task)["checkout"], Value::Null);
}

#[test]
fn each_change_writes_one_checkout_entry_with_the_old_and_new_values() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    let first = checkouts.folder("a/first");
    let second = checkouts.folder("a/second");
    let caller = &checkouts.caller;
    let one = json!({"machine": "m", "path": first});
    let two = json!({"machine": "n", "path": second});

    caller.json(&["checkout", "set", task, arg(&first), "--machine", "m"]);
    caller.json(&["checkout", "set", task, arg(&first), "--machine", "m"]);
    caller.json(&[
        "checkout",
        "set",
        task,
        arg(&second),
        "--machine",
        "n",
        "--replace",
    ]);
    caller.json(&["checkout", "clear", task]);
    caller.json(&["checkout", "clear", task]);
    let _ = caller.run(&["checkout", "set", task, arg(&first), "--machine", "m"]);
    caller.json(&["checkout", "clear", task]);

    let entries: Vec<Value> = checkouts
        .entries(task)
        .iter()
        .map(|entry| entry["checkout"].clone())
        .collect();
    assert_eq!(
        entries,
        [
            json!({"from": one, "to": null}),
            json!({"from": null, "to": one}),
            json!({"from": two, "to": null}),
            json!({"from": one, "to": two}),
            json!({"from": null, "to": one}),
        ]
    );
    let human = caller.run(&["record", "updates", task]).ok();
    assert!(
        human.contains(&format!(
            "checkout m {} -> n {}",
            first.display(),
            second.display()
        )),
        "{human}"
    );
    assert!(
        human.contains(&format!("checkout n {} -> none", second.display())),
        "{human}"
    );

    // Refusals write nothing.
    caller.json(&["checkout", "set", task, arg(&first), "--machine", "m"]);
    caller
        .run(&["checkout", "set", task, arg(&second), "--machine", "m"])
        .refused(1, "checkout-exists");
    assert_eq!(checkouts.entries(task).len(), 6);
}

#[test]
fn two_tasks_may_hold_the_same_checkout() {
    let checkouts = Checkouts::new();
    let folder = checkouts.folder("a/shared");
    let other = checkouts.open("task");
    for task in [checkouts.task.as_str(), &other] {
        checkouts
            .caller
            .json(&["checkout", "set", task, arg(&folder), "--machine", "m"]);
    }
    for task in [checkouts.task.as_str(), &other] {
        assert_eq!(
            checkouts.show(task)["checkout"],
            json!({"machine": "m", "path": folder})
        );
    }
}

#[test]
fn show_reports_the_checkout_or_null() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    let folder = checkouts.folder("a/work");
    let shown = checkouts.show(task);
    assert!(shown.as_object().unwrap().contains_key("checkout"));
    assert_eq!(shown["checkout"], Value::Null);
    let human = |checkouts: &Checkouts| checkouts.caller.run(&["record", "show", task]).ok();
    assert!(!human(&checkouts).contains("Checkout"));

    checkouts
        .caller
        .json(&["checkout", "set", task, arg(&folder), "--machine", "m"]);
    assert_eq!(
        checkouts.show(task)["checkout"],
        json!({"machine": "m", "path": folder})
    );
    assert!(
        human(&checkouts).contains(&format!("\nCheckout m {}", folder.display())),
        "{}",
        human(&checkouts)
    );
    let listed = checkouts.caller.json(&["record", "list"]);
    assert_eq!(
        listed["records"][0]["checkout"],
        json!({"machine": "m", "path": folder})
    );
}
