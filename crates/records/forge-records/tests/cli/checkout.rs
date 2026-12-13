//! Checkout: `checkout set` and `checkout clear`, the Workspace Marker guard above the Path, the
//! rules the daemon keeps, the Update Log entries, and how `show` reports a Checkout.
use crate::support::{Caller, World, arg};
use serde_json::{Value, json};
use std::{fs, os::unix::fs::symlink, path::PathBuf};

/// Workspaces `a` and `b`, the folders `a` and `b` under the root linked to them, and a Task in
/// `a`. The caller stands outside every linked folder.
struct Checkouts {
    world: World,
    caller: Caller,
    task: String,
}

impl Checkouts {
    fn new() -> Self {
        let world = World::new();
        let caller = world.person().in_directory(world.root());
        for id in ["a", "b"] {
            caller.json(&["workspace", "add", id]);
            let linked = world.root().join(id);
            fs::create_dir(&linked).unwrap();
            caller.json(&["workspace", "link", id, arg(&linked)]);
        }
        let mut checkouts = Self {
            world,
            caller,
            task: String::new(),
        };
        checkouts.task = checkouts.open("task", "a");
        checkouts
    }

    /// A new folder under the root, with its parents.
    fn folder(&self, path: &str) -> PathBuf {
        let folder = self.world.root().join(path);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    /// Opens a Record of this type in `workspace`, returning its id.
    fn open(&self, record_type: &str, workspace: &str) -> String {
        let args: &[&str] = match record_type {
            "task" => &["task", "open", "--body", "Work", "--no-projects"],
            "spec" => &["spec", "open", "--body", "Plan", "--project", "x"],
            "wayfinder" => &["wayfinder", "open", "--body", "Map", "--no-projects"],
            "initiative" => &["initiative", "open", "--body", "Aim", "--no-projects"],
            "generic" => &["record", "open", "--body", "Note", "--no-projects"],
            _ => unreachable!(),
        };
        if record_type == "spec" {
            self.caller
                .json(&["project", "add", "x", "--workspace", workspace]);
        }
        self.caller
            .json(&[args, &["--workspace", workspace]].concat())["id"]
            .as_u64()
            .unwrap()
            .to_string()
    }

    fn show(&self, record: &str) -> Value {
        self.caller
            .json(&["record", "show", record, "--workspace", "a"])
    }

    /// The Task's Update Log entries of kind `checkout`, newest first.
    fn entries(&self, record: &str) -> Vec<Value> {
        self.caller
            .json(&["record", "updates", record, "--workspace", "a"])["updates"]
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
    assert_eq!(
        inside.json(&["checkout", "set", task, "--machine", "laptop"]),
        json!({
            "task": task.parse::<u64>().unwrap(),
            "workspace": "a",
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

    // A symlink, even one outside every linked folder, resolves to its target, and the marker
    // is looked for above the target.
    let alias = checkouts.world.root().join("alias");
    symlink(&target, &alias).unwrap();
    let other = checkouts.open("task", "a");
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
fn the_marker_above_the_path_must_name_the_tasks_workspace() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    let other = checkouts.folder("b/work");

    // The walk starts at the path, not at the current directory, which is linked to `a`.
    let in_a = checkouts
        .caller
        .clone()
        .in_directory(checkouts.world.root().join("a"));
    let message = in_a
        .run(&[
            "checkout",
            "set",
            task,
            arg(&other),
            "--machine",
            "m",
            "--json",
        ])
        .refused_json(1, "checkout-other-workspace");
    assert!(
        message.contains("Workspace b") && message.contains("Workspace a"),
        "{message}"
    );
    assert_eq!(checkouts.show(task)["checkout"], Value::Null);

    // A Task in `b` takes the same folder.
    let in_b = checkouts.open("task", "b");
    assert_eq!(
        in_a.json(&["checkout", "set", &in_b, arg(&other), "--machine", "m"])["workspace"],
        "b"
    );
}

#[test]
fn an_unlinked_path_is_refused_before_the_daemon_is_called() {
    let mut checkouts = Checkouts::new();
    let task = checkouts.task.clone();
    let unlinked = checkouts.folder("unlinked");
    let refused = |checkouts: &Checkouts| {
        let message = checkouts
            .caller
            .run(&["checkout", "set", &task, arg(&unlinked), "--machine", "m"])
            .refused(1, "checkout-unlinked");
        assert!(
            message.contains("hint: forge-records workspace link"),
            "{message}"
        );
        assert!(message.contains(arg(&unlinked)), "{message}");
    };
    refused(&checkouts);
    // With no daemon to ask, it fails the same way.
    checkouts.world.stop();
    refused(&checkouts);
}

#[test]
fn only_a_task_holds_a_checkout() {
    let checkouts = Checkouts::new();
    let folder = checkouts.world.root().join("a");
    let wayfinder = checkouts.open("wayfinder", "a");
    let grilling = checkouts.caller.json(&[
        "grilling",
        "open",
        "--body",
        "Ask",
        "--wayfinder",
        &wayfinder,
        "--workspace",
        "a",
    ])["id"]
        .to_string();
    for record in [
        checkouts.open("spec", "a"),
        wayfinder,
        grilling,
        checkouts.open("initiative", "a"),
        checkouts.open("generic", "a"),
    ] {
        checkouts
            .caller
            .run(&["checkout", "set", &record, arg(&folder), "--machine", "m"])
            .refused(1, "checkout-not-task");
        checkouts
            .caller
            .run(&["checkout", "clear", &record, "--json"])
            .refused_json(1, "checkout-not-task");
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
    assert_eq!(
        set(&first, "m", &[]).ok(),
        format!("Task {task} Checkout m {}\n", first.display())
    );
    assert_eq!(
        set(&first, "m", &[]).ok(),
        format!("Task {task} already has Checkout m {}\n", first.display())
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
        format!("Cleared Task {task}'s Checkout\n")
    );
    assert_eq!(checkouts.show(task)["checkout"], Value::Null);
    assert_eq!(
        checkouts.caller.json(&["checkout", "clear", task])["changed"],
        false
    );
    assert_eq!(
        checkouts.caller.run(&["checkout", "clear", task]).ok(),
        format!("Task {task} has no Checkout\n")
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
    caller.json(&["record", "start", task, "--workspace", "a"]);
    caller.json(&["checkout", "set", task, arg(&first), "--machine", "m"]);
    caller.json(&["record", "done", task, "--workspace", "a"]);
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

    caller.json(&[
        "record",
        "reopen",
        task,
        "--message",
        "More",
        "--workspace",
        "a",
    ]);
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
    let human = caller
        .run(&["record", "updates", task, "--workspace", "a"])
        .ok();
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
    let other = checkouts.open("task", "a");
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
    let human = |checkouts: &Checkouts| {
        checkouts
            .caller
            .run(&["record", "show", task, "--workspace", "a"])
            .ok()
    };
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
    let listed = checkouts
        .caller
        .json(&["record", "list", "--workspace", "a"]);
    assert_eq!(
        listed["records"][0]["checkout"],
        json!({"machine": "m", "path": folder})
    );
}

#[test]
fn checkout_takes_no_workspace() {
    let checkouts = Checkouts::new();
    let task = checkouts.task.as_str();
    let folder = checkouts.world.root().join("a");
    for args in [
        vec!["checkout", "set", task, arg(&folder), "--workspace", "a"],
        vec!["checkout", "clear", task, "--workspace", "a"],
    ] {
        let message = checkouts.caller.run(&args).refused(2, "usage");
        assert!(message.contains("--workspace"), "{message}");
    }
    assert_eq!(checkouts.show(task)["checkout"], Value::Null);
}
