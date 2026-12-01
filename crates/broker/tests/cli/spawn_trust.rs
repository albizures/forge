//! Directories that a vendor would ask its user about.
use crate::support::{Caller, FakeHerdr, Shell, World};
use serde_json::json;
use std::{fs, os::unix::fs::PermissionsExt, path::PathBuf};

struct Trial {
    world: World,
    herdr: FakeHerdr,
    planner: Caller,
    _shell: Shell,
}

impl Trial {
    fn new() -> Self {
        let world = World::new();
        let shell = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        let planner = world.parent("planner");
        fs::remove_file(world.root().join(".claude.json")).unwrap();
        fs::create_dir_all(world.root().join("work/inner")).unwrap();
        Self {
            world,
            herdr,
            planner,
            _shell: shell,
        }
    }

    fn file(&self, vendor: &str) -> PathBuf {
        let root = self.world.root();
        match vendor {
            "claude" => root.join(".claude.json"),
            _ => root.join(".pi/agent/trust.json"),
        }
    }

    /// Spawns in `work/inner` with this in the vendor's file, and returns whether that went on.
    /// Either way the file must stay as it is.
    #[track_caller]
    fn spawns(&self, vendor: &str, contents: &[u8], more: &[&str]) -> bool {
        let file = self.file(vendor);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(&file, contents).unwrap();
        let beside = || fs::read_dir(file.parent().unwrap()).unwrap().count();
        let before = beside();
        let spawned = self.spawns_as_it_is(vendor, more);
        assert_eq!(fs::read(&file).unwrap(), contents);
        assert_eq!(beside(), before);
        spawned
    }

    #[track_caller]
    fn spawns_as_it_is(&self, vendor: &str, more: &[&str]) -> bool {
        let before = self.herdr.params("tab.create").len();
        let spawn = [&["spawn", vendor, "--cwd", "inner"], more].concat();
        let ran = self.planner.run_input(&spawn, "Look.");
        let opened = self.herdr.params("tab.create").len() - before;
        if ran.code == 0 {
            assert_eq!(opened, 1);
            return true;
        }
        let refused = ran.failed(1);
        assert!(refused.starts_with("refused: "), "{refused}");
        assert!(refused.contains("\nnext: tell your user, who can trust it by"));
        assert_eq!(opened, 0);
        false
    }
}

#[test]
fn claude_needs_the_directory_or_one_above_accepted() {
    let trial = Trial::new();
    let work = trial.world.work();
    let inner = format!("{work}/inner");
    let beside = format!("{work}/inn");
    let below = format!("{inner}/below");
    let spawns = |entries: &[(&str, bool)]| {
        let projects: serde_json::Map<_, _> = entries
            .iter()
            .map(|(path, accepted)| {
                let project = json!({"allowedTools": [], "hasTrustDialogAccepted": accepted});
                ((*path).to_owned(), project)
            })
            .collect();
        let file = json!({"numStartups": 3, "projects": projects}).to_string();
        trial.spawns("claude", file.as_bytes(), &[])
    };
    assert!(spawns(&[(&inner, true)]));
    assert!(spawns(&[(&work, true)]));
    // As Claude was seen to do.
    assert!(spawns(&[(&work, true), (&inner, false)]));
    assert!(!spawns(&[]));
    assert!(!spawns(&[(&inner, false)]));
    assert!(!spawns(&[(&beside, true), (&below, true)]));
}

#[test]
fn pi_needs_any_decision_on_the_directory_or_one_above() {
    let trial = Trial::new();
    let work = trial.world.work();
    let inner = format!("{work}/inner");
    let spawns = |file: serde_json::Value| trial.spawns("pi", file.to_string().as_bytes(), &[]);
    assert!(spawns(json!({inner.as_str(): true})));
    assert!(spawns(json!({inner.as_str(): false})));
    assert!(spawns(json!({work.as_str(): false, inner.as_str(): null})));
    assert!(!spawns(json!({})));
    assert!(!spawns(json!({inner.as_str(): null})));
    assert!(!spawns(json!({format!("{work}/inn"): true})));
    let marked = format!("\u{feff}{}", json!({work.as_str(): true}));
    assert!(trial.spawns("pi", marked.as_bytes(), &[]));
}

#[test]
fn files_that_are_unfamiliar_are_refused() {
    let trial = Trial::new();
    let work = trial.world.work();
    let claude = [
        String::new(),
        "{".to_owned(),
        "[]".to_owned(),
        "null".to_owned(),
        json!({"projects": [work]}).to_string(),
        json!({"projects": {work.as_str(): true}}).to_string(),
        json!({"projects": {work.as_str(): {"hasTrustDialogAccepted": "yes"}}}).to_string(),
        json!({"projects": {work.as_str(): {"trusted": true}}}).to_string(),
        json!({"trusted": [work]}).to_string(),
    ];
    for file in claude {
        assert!(!trial.spawns("claude", file.as_bytes(), &[]), "{file}");
    }
    let pi = [
        String::new(),
        "[]".to_owned(),
        json!({work.as_str(): "yes"}).to_string(),
        json!({work.as_str(): true, "/elsewhere": {"trusted": true}}).to_string(),
    ];
    for file in pi {
        assert!(!trial.spawns("pi", file.as_bytes(), &[]), "{file}");
    }
    for vendor in ["claude", "pi"] {
        assert!(!trial.spawns(vendor, b"\xff\xfe", &[]));
    }
}

#[test]
fn files_that_are_missing_or_unreadable_are_refused() {
    let trial = Trial::new();
    for vendor in ["claude", "pi"] {
        assert!(!trial.spawns_as_it_is(vendor, &[]));
        // Nothing was made in their place.
        assert!(!trial.file(vendor).exists());
        fs::create_dir_all(trial.file(vendor)).unwrap();
        assert!(!trial.spawns_as_it_is(vendor, &[]));
    }
    let accepted = json!({trial.world.work(): true}).to_string();
    let file = trial.file("pi");
    fs::remove_dir(&file).unwrap();
    fs::write(&file, &accepted).unwrap();
    fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
    // Root reads it all the same.
    if fs::read(&file).is_err() {
        assert!(!trial.spawns_as_it_is("pi", &[]));
    }
    fs::set_permissions(&file, fs::Permissions::from_mode(0o600)).unwrap();
    assert!(trial.spawns_as_it_is("pi", &[]));
}

#[test]
fn each_account_has_its_own() {
    let trial = Trial::new();
    let work = trial.world.work();
    let root = trial.world.root();
    let accepted = json!({"projects": {work.as_str(): {"hasTrustDialogAccepted": true}}});
    // Claude's own choice keeps it beside its directory, and any other inside.
    for directory in ["other", ".claude"] {
        fs::create_dir(root.join(directory)).unwrap();
    }
    trial.world.trust_claude(&accepted);
    let (other, usual) = (root.join("other"), root.join(".claude"));
    let [other, usual] = [&other, &usual].map(|directory| directory.to_str().unwrap());
    assert!(trial.spawns_as_it_is("claude", &[]));
    assert!(!trial.spawns_as_it_is("claude", &["--config-dir", other]));
    assert!(!trial.spawns_as_it_is("claude", &["--config-dir", usual]));
    fs::write(root.join("other/.claude.json"), accepted.to_string()).unwrap();
    assert!(trial.spawns_as_it_is("claude", &["--config-dir", other]));
    let refused = trial
        .planner
        .clone()
        .env("CLAUDE_CONFIG_DIR", usual)
        .run_input(&["spawn", "claude"], "Look.")
        .failed(1);
    assert_eq!(
        refused,
        format!(
            "refused: {work} is not trusted by Claude in ~/.claude.\n\
             next: tell your user, who can trust it by starting Claude there once.\n"
        )
    );
    fs::write(
        root.join("other/trust.json"),
        json!({work: true}).to_string(),
    )
    .unwrap();
    assert!(!trial.spawns_as_it_is("pi", &[]));
    assert!(trial.spawns_as_it_is("pi", &["--config-dir", other]));
}

#[test]
fn a_directory_counts_as_what_it_links_to() {
    let trial = Trial::new();
    let root = trial.world.root();
    std::os::unix::fs::symlink(root.join("work/inner"), root.join("link")).unwrap();
    let linked = root.canonicalize().unwrap().join("link");
    let accepted = json!({"hasTrustDialogAccepted": true});
    trial
        .world
        .trust_claude(&json!({"projects": {linked.to_str().unwrap(): accepted}}));
    let spawn = ["spawn", "claude", "--cwd", "../link"];
    trial.planner.run_input(&spawn, "Look.").failed(1);
    let inner = format!("{}/inner", trial.world.work());
    trial
        .world
        .trust_claude(&json!({"projects": {inner: accepted}}));
    trial.planner.run_input(&spawn, "Look.").ok();
}

#[test]
fn the_check_can_be_skipped() {
    let trial = Trial::new();
    for vendor in ["claude", "pi"] {
        assert!(trial.spawns_as_it_is(vendor, &["--skip-trust-check"]));
    }
    for decided in ["--approve", "-a", "--no-approve", "-na"] {
        assert!(trial.spawns_as_it_is("pi", &["--", decided]), "{decided}");
        // As the value of another flag it decides nothing.
        assert!(!trial.spawns_as_it_is("pi", &["--", "--system-prompt", decided]));
    }
    assert!(!trial.spawns_as_it_is("pi", &["--", "--approve=yes"]));
    assert!(!trial.spawns_as_it_is("claude", &["--", "--approve"]));
    assert!(!trial.world.root().join(".pi").exists());
    assert!(!trial.file("claude").exists());
}
