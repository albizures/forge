//! `forge-workspaces root-link check` and `create`: the Root Links of a Workspace Root, made from
//! the Root Link List in its Source Repository.
use crate::support::{World, arg, repository};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};

/// A Workspace `factory` whose Project `workspace` is the Source Repository, holding this Root
/// Link List and a file or folder for each target it names.
struct Rooted {
    world: World,
    root: PathBuf,
    source: PathBuf,
}

impl Rooted {
    fn new(list: &str) -> Self {
        Self::in_world(World::new(), list)
    }

    fn in_world(world: World, list: &str) -> Self {
        let root = world.workspace("factory");
        let source = repository(&root.join("workspace"));
        fs::write(source.join("root-links.json"), list).unwrap();
        world
            .person()
            .in_directory(&root)
            .run(&["project", "add", "workspace", "workspace"])
            .ok();
        Self {
            world,
            root,
            source,
        }
    }

    /// Makes a file in the Source Repository, with its folders.
    fn target(&self, path: &str) -> &Self {
        let file = self.source.join(path);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, path).unwrap();
        self
    }

    fn json(&self, args: &[&str]) -> Value {
        self.world.person().in_directory(&self.root).json(args)
    }
}

/// Everything under a folder, by path relative to it: `dir`, `file`, or `link -> <destination>`.
fn snapshot(folder: &Path) -> BTreeMap<String, String> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_owned()];
    while let Some(current) = folders.pop() {
        for entry in fs::read_dir(&current).unwrap() {
            let path = entry.unwrap().path();
            let relative = path.strip_prefix(folder).unwrap().display().to_string();
            let metadata = fs::symlink_metadata(&path).unwrap();
            let kind = if metadata.is_symlink() {
                format!("link -> {}", fs::read_link(&path).unwrap().display())
            } else if metadata.is_dir() {
                folders.push(path);
                "dir".to_owned()
            } else {
                "file".to_owned()
            };
            found.insert(relative, kind);
        }
    }
    found
}

/// The `(word, path)` of each finding.
fn findings(report: &Value) -> Vec<(String, String)> {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .map(|finding| {
            assert!(finding["message"].as_str().is_some_and(|m| !m.is_empty()));
            (
                finding["word"].as_str().unwrap().to_owned(),
                finding["path"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[test]
fn check_reports_each_missing_root_link_and_changes_nothing() {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md", ".claude/skills": "skills"}"#);
    rooted.target("AGENTS.md").target("skills/a/SKILL.md");
    let before = snapshot(&rooted.root);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(report["workspace"], "factory");
    assert_eq!(
        findings(&report),
        [
            (
                "root-link-missing".to_owned(),
                arg(&rooted.root.join(".claude/skills")).to_owned()
            ),
            (
                "root-link-missing".to_owned(),
                arg(&rooted.root.join("AGENTS.md")).to_owned()
            ),
        ]
    );
    assert_eq!(snapshot(&rooted.root), before);
}

/// The shape of the `factory` Workspace's own list.
const REAL_LIST: &str = r#"{
  "AGENTS.md": "AGENTS.md",
  ".agents": ".agents",
  "docs": "docs",
  "skills-lock.json": "skills-lock.json",
  ".ignore": "root.ignore",
  ".claude/skills": ".claude/skills",
  ".claude/settings.json": ".claude/settings.json"
}"#;

fn real() -> Rooted {
    let rooted = Rooted::new(REAL_LIST);
    for target in [
        "AGENTS.md",
        ".agents/skills/a/SKILL.md",
        "docs/agents/a.md",
        "skills-lock.json",
        "root.ignore",
        ".claude/skills/a",
        ".claude/settings.json",
    ] {
        rooted.target(target);
    }
    rooted
}

#[test]
fn create_makes_every_missing_root_link_in_an_empty_root_and_a_real_claude_folder() {
    let rooted = real();
    let created = rooted.json(&["root-link", "create"]);
    assert_eq!(created["leftovers"], serde_json::json!([]));
    let mut made: Vec<&str> = created["made"]
        .as_array()
        .unwrap()
        .iter()
        .map(|path| path.as_str().unwrap())
        .collect();
    made.sort_unstable();
    let mut expected: Vec<String> = [
        ".agents",
        ".claude/settings.json",
        ".claude/skills",
        ".ignore",
        "AGENTS.md",
        "docs",
        "skills-lock.json",
    ]
    .iter()
    .map(|path| arg(&rooted.root.join(path)).to_owned())
    .collect();
    expected.sort_unstable();
    assert_eq!(made, expected);

    let root = snapshot(&rooted.root);
    let at_root = |path: &str| root.get(path).map(String::as_str);
    // Written relative to the folder each is in, and a path may differ from its target's.
    assert_eq!(at_root("AGENTS.md"), Some("link -> workspace/AGENTS.md"));
    assert_eq!(at_root(".ignore"), Some("link -> workspace/root.ignore"));
    assert_eq!(at_root(".claude"), Some("dir"));
    assert_eq!(
        at_root(".claude/skills"),
        Some("link -> ../workspace/.claude/skills")
    );
    assert_eq!(
        at_root(".claude/settings.json"),
        Some("link -> ../workspace/.claude/settings.json")
    );
    assert_eq!(
        fs::read_to_string(rooted.root.join(".ignore")).unwrap(),
        "root.ignore"
    );
    assert_eq!(
        rooted.json(&["root-link", "check"])["findings"],
        serde_json::json!([])
    );
}

#[test]
fn a_second_create_changes_nothing() {
    let rooted = real();
    rooted.json(&["root-link", "create"]);
    let before = snapshot(&rooted.root);
    let again = rooted.json(&["root-link", "create"]);
    assert_eq!(again, serde_json::json!({"made": [], "leftovers": []}));
    assert_eq!(snapshot(&rooted.root), before);
}

#[test]
fn create_makes_only_the_missing_root_links() {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md", "docs": "docs", "tools": "tools"}"#);
    rooted
        .target("AGENTS.md")
        .target("docs/a.md")
        .target("tools/a");
    // An existing link naming the listed target counts, relative or absolute.
    std::os::unix::fs::symlink("workspace/AGENTS.md", rooted.root.join("AGENTS.md")).unwrap();
    std::os::unix::fs::symlink(rooted.source.join("docs"), rooted.root.join("docs")).unwrap();
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [(
            "root-link-missing".to_owned(),
            arg(&rooted.root.join("tools")).to_owned()
        )]
    );
    let created = rooted.json(&["root-link", "create"]);
    assert_eq!(
        created["made"],
        serde_json::json!([arg(&rooted.root.join("tools"))])
    );
    let root = snapshot(&rooted.root);
    assert_eq!(root["AGENTS.md"], "link -> workspace/AGENTS.md");
    assert_eq!(
        root["docs"],
        format!("link -> {}", rooted.source.join("docs").display())
    );
    assert_eq!(root["tools"], "link -> workspace/tools");
}

const BOTH: [&str; 2] = ["check", "create"];

/// Runs both commands with `--json` from the root, asserting each refused with this word and
/// changed nothing, and returns their messages.
fn refused_both(rooted: &Rooted, word: &str) -> Vec<String> {
    let before = snapshot(&rooted.root);
    let messages = BOTH
        .iter()
        .map(|command| {
            rooted
                .world
                .person()
                .in_directory(&rooted.root)
                .run(&["root-link", command, "--json"])
                .refused_json(1, word)
        })
        .collect();
    assert_eq!(snapshot(&rooted.root), before);
    messages
}

#[test]
fn a_workspace_without_a_root_link_list_has_no_source_repository() {
    let rooted = Rooted::new("{}");
    fs::remove_file(rooted.source.join("root-links.json")).unwrap();
    refused_both(&rooted, "no-source-repository");
}

#[test]
fn several_projects_with_a_root_link_list_are_refused_and_named() {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    let other = repository(&rooted.root.join("shared"));
    fs::write(other.join("root-links.json"), "{}").unwrap();
    rooted
        .world
        .person()
        .in_directory(&rooted.root)
        .run(&["project", "add", "shared", "shared"])
        .ok();
    for message in refused_both(&rooted, "ambiguous-source-repository") {
        assert!(
            message.contains("shared") && message.contains("workspace"),
            "{message}"
        );
    }
}

#[test]
fn a_source_repository_that_is_missing_is_refused() {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted.target("AGENTS.md");
    fs::remove_dir_all(rooted.source.join(".git")).unwrap();
    refused_both(&rooted, "repository-missing");
}

#[test]
fn a_list_that_cant_be_read_isnt_json_or_isnt_an_object_is_refused() {
    let rooted = Rooted::new("{}");
    let list = rooted.source.join("root-links.json");
    for written in ["{\"AGENTS.md\": ", "[\"AGENTS.md\"]", "\"AGENTS.md\""] {
        fs::write(&list, written).unwrap();
        refused_both(&rooted, "invalid-root-link-list");
    }
    fs::remove_file(&list).unwrap();
    std::os::unix::fs::symlink("nowhere.json", &list).unwrap();
    refused_both(&rooted, "invalid-root-link-list");
}

#[test]
fn the_workspace_is_selected_as_project_list_selects_it() {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted.target("AGENTS.md");
    let missing = || {
        vec![(
            "root-link-missing".to_owned(),
            arg(&rooted.root.join("AGENTS.md")).to_owned(),
        )]
    };
    let person = rooted.world.person();
    // From a subfolder.
    let report = person
        .clone()
        .in_directory(&rooted.source)
        .json(&["root-link", "check"]);
    assert_eq!(findings(&report), missing());
    // From outside every root, only with --workspace.
    for command in BOTH {
        person
            .run(&["root-link", command, "--json"])
            .refused_json(1, "no-workspace");
    }
    let report = person.json(&["root-link", "check", "--workspace", "factory"]);
    assert_eq!(findings(&report), missing());
    let created = person.json(&["root-link", "create", "--workspace", "factory"]);
    assert_eq!(
        created["made"],
        serde_json::json!([arg(&rooted.root.join("AGENTS.md"))])
    );
}

#[test]
fn the_commands_take_no_other_option() {
    let rooted = Rooted::new("{}");
    for command in BOTH {
        for extra in ["--force", "--project", "AGENTS.md"] {
            rooted
                .world
                .person()
                .in_directory(&rooted.root)
                .run(&["root-link", command, extra])
                .refused(2, "usage");
        }
    }
}

#[test]
fn a_create_that_fails_while_writing_says_what_was_made_and_a_rerun_finishes() {
    use std::os::unix::fs::PermissionsExt;
    // Made in sorted order: AGENTS.md, n/AGENTS.md in a new folder, then z/AGENTS.md in a folder
    // that refuses writing.
    let rooted = Rooted::new(
        r#"{"AGENTS.md": "AGENTS.md", "n/AGENTS.md": "AGENTS.md", "z/AGENTS.md": "AGENTS.md"}"#,
    );
    rooted.target("AGENTS.md");
    let locked = rooted.root.join("z");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o555)).unwrap();
    let message = rooted
        .world
        .person()
        .in_directory(&rooted.root)
        .run(&["root-link", "create", "--json"])
        .refused_json(1, "refused");
    let (made, not_made) = message.split_once("Not made").unwrap();
    assert!(
        made.contains(arg(&rooted.root.join("AGENTS.md"))),
        "{message}"
    );
    assert!(
        not_made.contains(arg(&locked.join("AGENTS.md"))),
        "{message}"
    );
    let folders = format!("Folders made: {}.", arg(&rooted.root.join("n")));
    assert!(made.contains(&folders), "{message}");
    assert!(rooted.root.join("AGENTS.md").is_symlink());

    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    let created = rooted.json(&["root-link", "create"]);
    assert_eq!(
        created["made"],
        serde_json::json!([arg(&locked.join("AGENTS.md"))])
    );
    assert_eq!(
        rooted.json(&["root-link", "check"])["findings"],
        serde_json::json!([])
    );
}

/// The message of the first finding with this word.
fn message_of(report: &Value, word: &str) -> String {
    let found = report["findings"].as_array().unwrap();
    let finding = found.iter().find(|finding| finding["word"] == word);
    finding.unwrap()["message"].as_str().unwrap().to_owned()
}

/// The `(word, path)` pair of a finding about a path under the root.
fn found(word: &str, rooted: &Rooted, path: &str) -> (String, String) {
    (word.to_owned(), arg(&rooted.root.join(path)).to_owned())
}

/// A list of four entries, with a real file, a real folder, a link elsewhere, and a link that
/// only reaches its listed target through another link at their paths, and an unlisted file.
fn in_the_way() -> Rooted {
    let rooted = Rooted::new(
        r#"{"a.md": "AGENTS.md", "b": "docs", "c.md": "AGENTS.md", "d.md": "AGENTS.md", "e.md": "AGENTS.md"}"#,
    );
    rooted.target("AGENTS.md").target("docs/a.md");
    fs::write(rooted.root.join("a.md"), "mine").unwrap();
    fs::create_dir(rooted.root.join("b")).unwrap();
    fs::write(rooted.root.join("b/mine.md"), "mine").unwrap();
    std::os::unix::fs::symlink("workspace/docs/a.md", rooted.root.join("c.md")).unwrap();
    std::os::unix::fs::symlink("workspace/AGENTS.md", rooted.root.join("via.md")).unwrap();
    std::os::unix::fs::symlink("via.md", rooted.root.join("d.md")).unwrap();
    fs::write(rooted.root.join("unlisted.md"), "mine").unwrap();
    rooted
}

#[test]
fn check_reports_a_file_a_folder_or_another_link_in_the_way_and_changes_nothing() {
    let rooted = in_the_way();
    let before = snapshot(&rooted.root);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [
            found("in-the-way", &rooted, "a.md"),
            found("in-the-way", &rooted, "b"),
            found("in-the-way", &rooted, "c.md"),
            found("in-the-way", &rooted, "d.md"),
            found("root-link-missing", &rooted, "e.md"),
            // The link `d.md` goes through.
            found("leftover", &rooted, "via.md"),
        ]
    );
    assert_eq!(snapshot(&rooted.root), before);
}

/// Runs `create --json` from the root, asserting it refused as blocked and changed nothing, and
/// returns its message.
fn blocked(rooted: &Rooted) -> String {
    let before = snapshot(&rooted.root);
    let ran =
        rooted
            .world
            .person()
            .in_directory(&rooted.root)
            .run(&["root-link", "create", "--json"]);
    let hint = "hint: forge-workspaces root-link check --json --workspace factory";
    assert!(ran.stderr.contains(hint), "{ran:?}");
    let message = ran.refused_json(1, "root-links-blocked");
    assert_eq!(snapshot(&rooted.root), before);
    message
}

#[test]
fn create_refuses_when_anything_is_in_the_way_naming_every_problem() {
    let rooted = in_the_way();
    let message = blocked(&rooted);
    assert_eq!(message.matches("in-the-way: ").count(), 4, "{message}");
    for path in ["a.md", "b", "c.md", "d.md"] {
        assert!(message.contains(arg(&rooted.root.join(path))), "{message}");
    }
    assert!(!message.contains("unlisted.md"), "{message}");
}

#[test]
fn one_problem_among_several_missing_root_links_makes_create_write_nothing() {
    let rooted = real();
    fs::write(rooted.root.join("AGENTS.md"), "mine").unwrap();
    let message = blocked(&rooted);
    assert!(
        message.contains(arg(&rooted.root.join("AGENTS.md"))),
        "{message}"
    );
    // Not even the `.claude` folder.
    assert!(!rooted.root.join(".claude").exists());
    assert_eq!(
        fs::read_to_string(rooted.root.join("AGENTS.md")).unwrap(),
        "mine"
    );
}

#[test]
fn a_parent_that_is_a_link_or_a_file_is_reported_once_and_blocks_create() {
    let rooted = Rooted::new(
        r#"{".claude/skills": "skills", ".claude/settings.json": "AGENTS.md", "tools/a": "AGENTS.md", "AGENTS.md": "AGENTS.md"}"#,
    );
    rooted.target("AGENTS.md").target("skills/a/SKILL.md");
    // A link to a real folder is still no real folder.
    fs::create_dir(rooted.root.join("elsewhere")).unwrap();
    std::os::unix::fs::symlink("elsewhere", rooted.root.join(".claude")).unwrap();
    fs::write(rooted.root.join("tools"), "mine").unwrap();
    let before = snapshot(&rooted.root);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(snapshot(&rooted.root), before);
    let mut found_now = findings(&report);
    found_now.sort();
    assert_eq!(
        found_now,
        [
            found("parent-not-folder", &rooted, ".claude"),
            found("parent-not-folder", &rooted, "tools"),
            found("root-link-missing", &rooted, "AGENTS.md"),
        ]
    );
    let message = blocked(&rooted);
    assert_eq!(
        message.matches("parent-not-folder: ").count(),
        2,
        "{message}"
    );
    assert!(
        fs::read_dir(rooted.root.join("elsewhere"))
            .unwrap()
            .next()
            .is_none()
    );
}

#[test]
fn a_parent_that_cant_be_entered_is_reported_and_nothing_below_it_is_called_missing() {
    use std::os::unix::fs::PermissionsExt;
    let rooted = Rooted::new(
        r#"{".claude/skills": "skills", ".claude/deep/settings.json": "AGENTS.md", "AGENTS.md": "AGENTS.md"}"#,
    );
    rooted.target("AGENTS.md").target("skills/a/SKILL.md");
    let locked = rooted.root.join(".claude");
    fs::create_dir(&locked).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();
    let before = snapshot(&rooted.root);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(snapshot(&rooted.root), before);
    let mut found_now = findings(&report);
    found_now.sort();
    assert_eq!(
        found_now,
        [
            found("cannot-inspect", &rooted, ".claude"),
            found("root-link-missing", &rooted, "AGENTS.md"),
        ]
    );
    let message = message_of(&report, "cannot-inspect");
    assert!(message.contains(arg(&locked)), "{message}");
    assert!(message.contains("Permission denied"), "{message}");
    let blocked_message = blocked(&rooted);
    assert!(
        blocked_message.contains("cannot-inspect: "),
        "{blocked_message}"
    );
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
}

/// A Root Link List of `AGENTS.md` and `.claude/skills`, made, with a Leftover dropped from the
/// list at the root and in `.claude`, and unlisted things that are no Leftovers beside them.
fn with_leftovers() -> Rooted {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md", ".claude/skills": "skills"}"#);
    rooted
        .target("AGENTS.md")
        .target("skills/a/SKILL.md")
        .target("docs/a.md");
    rooted.json(&["root-link", "create"]);
    let link = |destination: &str, at: &str| {
        std::os::unix::fs::symlink(destination, rooted.root.join(at)).unwrap();
    };
    // Dropped from the list, relative and absolute, and one whose target is gone.
    link("workspace/docs", "docs");
    link(arg(&rooted.source.join("AGENTS.md")), "OLD.md");
    link("workspace/gone.md", "gone.md");
    link("../workspace/docs/a.md", ".claude/settings.json");
    // Not Leftovers: links elsewhere, a real file, and a link in a folder the list doesn't use.
    fs::create_dir(rooted.root.join("elsewhere")).unwrap();
    link("elsewhere", "mine");
    fs::write(rooted.root.join("notes.md"), "mine").unwrap();
    fs::create_dir(rooted.root.join("tools")).unwrap();
    link("../workspace/docs", "tools/docs");
    // Nor deeper folders.
    fs::create_dir(rooted.root.join(".claude/deep")).unwrap();
    link("../../workspace/docs", ".claude/deep/docs");
    rooted
}

/// The `(word, path)` of each Leftover `with_leftovers` made, by path.
fn the_leftovers(rooted: &Rooted) -> Vec<(String, String)> {
    [".claude/settings.json", "OLD.md", "docs", "gone.md"]
        .iter()
        .map(|path| found("leftover", rooted, path))
        .collect()
}

#[test]
fn check_reports_each_leftover_and_changes_nothing() {
    let rooted = with_leftovers();
    let before = snapshot(&rooted.root);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(findings(&report), the_leftovers(&rooted));
    assert_eq!(snapshot(&rooted.root), before);
}

/// The `(word, path)` of each of `create`'s Leftovers.
fn leftovers(created: &Value) -> Vec<(String, String)> {
    findings(&serde_json::json!({"findings": created["leftovers"]}))
}

#[test]
fn create_lists_the_leftovers_keeps_them_and_still_makes_the_missing_root_links() {
    let rooted = with_leftovers();
    fs::remove_file(rooted.root.join("AGENTS.md")).unwrap();
    let before = snapshot(&rooted.root);
    let created = rooted.json(&["root-link", "create"]);
    assert_eq!(
        created["made"],
        serde_json::json!([arg(&rooted.root.join("AGENTS.md"))])
    );
    assert_eq!(leftovers(&created), the_leftovers(&rooted));
    let mut after = snapshot(&rooted.root);
    assert_eq!(
        after.remove("AGENTS.md").as_deref(),
        Some("link -> workspace/AGENTS.md")
    );
    assert_eq!(after, before);
}

#[test]
fn a_folder_that_cant_be_searched_for_leftovers_is_reported_and_doesnt_block_create() {
    use std::os::unix::fs::PermissionsExt;
    let rooted = with_leftovers();
    fs::remove_file(rooted.root.join("AGENTS.md")).unwrap();
    // Entered, but not listed.
    let locked = rooted.root.join(".claude");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o300)).unwrap();
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [
            found("cannot-inspect", &rooted, ".claude"),
            found("root-link-missing", &rooted, "AGENTS.md"),
            found("leftover", &rooted, "OLD.md"),
            found("leftover", &rooted, "docs"),
            found("leftover", &rooted, "gone.md"),
        ]
    );
    let message = message_of(&report, "cannot-inspect");
    assert!(message.contains(arg(&locked)), "{message}");
    assert!(message.contains("Permission denied"), "{message}");

    let created = rooted.json(&["root-link", "create"]);
    assert_eq!(
        created["made"],
        serde_json::json!([arg(&rooted.root.join("AGENTS.md"))])
    );
    assert_eq!(
        leftovers(&created).first(),
        Some(&found("cannot-inspect", &rooted, ".claude"))
    );
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
}

#[test]
fn a_listed_root_path_is_never_a_leftover_and_an_invalid_list_yields_none() {
    let rooted = with_leftovers();
    let list = rooted.source.join("root-links.json");
    // `docs` is listed with a target that can't be used, and `OLD.md` in another case.
    fs::write(
        &list,
        r#"{"AGENTS.md": "AGENTS.md", ".claude/skills": "skills", "docs": "../docs", "old.md": "AGENTS.md"}"#,
    )
    .unwrap();
    let report = rooted.json(&["root-link", "check"]);
    let leftovers: Vec<String> = findings(&report)
        .into_iter()
        .filter(|(word, _)| word == "leftover")
        .map(|(_, path)| path)
        .collect();
    assert_eq!(
        leftovers,
        [
            arg(&rooted.root.join(".claude/settings.json")),
            arg(&rooted.root.join("gone.md")),
        ]
    );
    fs::write(&list, "[").unwrap();
    for message in refused_both(&rooted, "invalid-root-link-list") {
        assert!(!message.contains("gone.md"), "{message}");
    }
}

#[test]
fn create_names_the_leftovers_in_its_plain_answer() {
    let rooted = with_leftovers();
    let shown = rooted
        .world
        .person()
        .in_directory(&rooted.root)
        .run(&["root-link", "create"])
        .ok();
    assert!(shown.starts_with("nothing to make"), "{shown}");
    assert_eq!(shown.matches("\nleftover: ").count(), 4, "{shown}");
    assert!(shown.contains(arg(&rooted.root.join("gone.md"))), "{shown}");
}

impl Rooted {
    /// Makes a link in the Source Repository and has git track it.
    fn tracked_link(&self, destination: &str, at: &str) -> &Self {
        let link = self.source.join(at);
        fs::create_dir_all(link.parent().unwrap()).unwrap();
        std::os::unix::fs::symlink(destination, &link).unwrap();
        crate::support::git(&self.source, &["add", at]);
        self
    }

    /// The `(word, path)` pair of a finding about a path in the Source Repository.
    fn in_source(&self, word: &str, path: &str) -> (String, String) {
        (word.to_owned(), arg(&self.source.join(path)).to_owned())
    }
}

#[test]
fn check_reports_a_tracked_link_that_is_broken() {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted
        .target("AGENTS.md")
        .tracked_link("gone.md", "broken.md")
        .tracked_link("loop.md", "loop.md")
        .tracked_link("AGENTS.md/a.md", "through-file.md")
        .tracked_link("AGENTS.md/", "slash.md")
        .tracked_link("docs/", "docs-slash");
    rooted.target("docs/a.md");
    rooted.json(&["root-link", "create"]);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [
            rooted.in_source("tracked-link-broken", "broken.md"),
            rooted.in_source("tracked-link-broken", "loop.md"),
            rooted.in_source("tracked-link-broken", "slash.md"),
            rooted.in_source("tracked-link-broken", "through-file.md"),
        ]
    );
}

#[test]
fn check_reports_a_tracked_link_that_leads_outside_even_one_that_comes_back() {
    let rooted = Rooted::new(r#"{".agents": ".agents"}"#);
    rooted
        .target(".agents/skills/a/SKILL.md")
        .target("AGENTS.md");
    fs::write(rooted.root.join("mine.md"), "mine").unwrap();
    rooted
        // Correct, through a correct link, and to a folder.
        .tracked_link("AGENTS.md", "fine.md")
        .tracked_link("../fine.md", "deep/fine.md")
        .tracked_link("../../.agents/skills/a", ".claude/skills/a")
        // Outside, and back through the folder above, through a Root Link, or through a link.
        .tracked_link("../mine.md", "outside.md")
        .tracked_link("../workspace/AGENTS.md", "back.md")
        .tracked_link("../../.agents/skills/a", "skills/a")
        .tracked_link("../outside.md", "deep/through.md");
    rooted.json(&["root-link", "create"]);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [
            rooted.in_source("tracked-link-outside", "back.md"),
            rooted.in_source("tracked-link-outside", "deep/through.md"),
            rooted.in_source("tracked-link-outside", "outside.md"),
            rooted.in_source("tracked-link-outside", "skills/a"),
        ]
    );
}

#[test]
fn check_reports_a_tracked_link_that_is_absolute_or_follows_one_apart_from_one_that_leads_outside()
{
    let rooted = Rooted::new(r#"{".agents": ".agents"}"#);
    rooted
        .target(".agents/skills/a/SKILL.md")
        .target("AGENTS.md");
    fs::write(rooted.root.join("mine.md"), "mine").unwrap();
    let absolute = |path: &Path| arg(path).to_owned();
    rooted
        .tracked_link(&absolute(&rooted.source.join("AGENTS.md")), "absolute.md")
        .tracked_link("absolute.md", "follows.md")
        .tracked_link(&absolute(&rooted.root.join("mine.md")), "outside.md")
        .tracked_link(&absolute(&rooted.root.join(".agents/skills/a")), "back")
        // Ends at a folder above the Source Repository.
        .tracked_link(&absolute(&rooted.root), "up");
    // Written through another name for the Workspace Root: still inside, unless it then goes
    // through a Root Link.
    let alias = rooted.root.parent().unwrap().join("alias");
    std::os::unix::fs::symlink(&rooted.root, &alias).unwrap();
    rooted
        .tracked_link(&absolute(&alias.join("workspace/AGENTS.md")), "alias.md")
        .tracked_link(&absolute(&alias.join(".agents/skills/a")), "alias-back");
    // Missing, outside; and through a link at the root to the Source Repository itself, which
    // only comes back.
    std::os::unix::fs::symlink("workspace", rooted.root.join("ws")).unwrap();
    rooted
        .tracked_link(&absolute(&rooted.root.join("gone.md")), "gone-outside.md")
        .tracked_link(&absolute(&rooted.root.join("ws/AGENTS.md")), "via-ws.md");
    // Round a loop outside, on the way down.
    let roots = rooted.root.parent().unwrap();
    std::os::unix::fs::symlink("loop", roots.join("loop")).unwrap();
    rooted.tracked_link(&absolute(&roots.join("loop/AGENTS.md")), "loop-outside.md");
    rooted.json(&["root-link", "create"]);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [
            rooted.in_source("tracked-link-absolute", "absolute.md"),
            rooted.in_source("tracked-link-outside", "alias-back"),
            rooted.in_source("tracked-link-absolute", "alias.md"),
            rooted.in_source("tracked-link-outside", "back"),
            rooted.in_source("tracked-link-absolute", "follows.md"),
            rooted.in_source("tracked-link-outside", "gone-outside.md"),
            rooted.in_source("tracked-link-outside", "loop-outside.md"),
            rooted.in_source("tracked-link-outside", "outside.md"),
            rooted.in_source("tracked-link-outside", "up"),
            rooted.in_source("tracked-link-outside", "via-ws.md"),
            found("leftover", &rooted, "ws"),
        ]
    );
}

#[test]
fn create_doesnt_look_at_tracked_links_and_untracked_links_are_never_mentioned() {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted
        .target("AGENTS.md")
        .tracked_link("gone.md", "broken.md")
        .tracked_link("../mine.md", "outside.md");
    std::os::unix::fs::symlink("gone.md", rooted.source.join("untracked.md")).unwrap();
    let created = rooted.json(&["root-link", "create"]);
    assert_eq!(
        created["made"],
        serde_json::json!([arg(&rooted.root.join("AGENTS.md"))])
    );
    assert_eq!(created["leftovers"], serde_json::json!([]));
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [
            rooted.in_source("tracked-link-broken", "broken.md"),
            rooted.in_source("tracked-link-outside", "outside.md"),
        ]
    );
}

#[test]
fn when_git_cant_list_the_tracked_links_check_says_so_and_reports_everything_else() {
    use crate::support::{Fault, GitWrapper, INJECTED};
    let mut world = World::without_daemon();
    let wrapper = GitWrapper::install(&world, "ls-files");
    world.start_with_git(wrapper.path());
    let rooted = Rooted::in_world(world, r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted
        .target("AGENTS.md")
        .tracked_link("gone.md", "broken.md");
    wrapper.set(Fault::Fail);
    let before = snapshot(&rooted.root);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(snapshot(&rooted.root), before);
    assert_eq!(
        findings(&report),
        [
            found("root-link-missing", &rooted, "AGENTS.md"),
            ("cannot-inspect".to_owned(), arg(&rooted.source).to_owned()),
        ]
    );
    let message = message_of(&report, "cannot-inspect");
    assert!(message.contains(INJECTED), "{message}");
    // Nor does it stop create.
    let created = rooted.json(&["root-link", "create"]);
    assert_eq!(
        created["made"],
        serde_json::json!([arg(&rooted.root.join("AGENTS.md"))])
    );
}

#[test]
fn a_tracked_link_that_cant_be_looked_at_is_reported_not_skipped() {
    use std::os::unix::fs::PermissionsExt;
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted
        .target("AGENTS.md")
        .tracked_link("../AGENTS.md", "locked/a.md");
    rooted.json(&["root-link", "create"]);
    let locked = rooted.source.join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o600)).unwrap();
    let report = rooted.json(&["root-link", "check"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        findings(&report),
        [rooted.in_source("cannot-inspect", "locked/a.md")]
    );
    let message = message_of(&report, "cannot-inspect");
    assert!(message.contains("Permission denied"), "{message}");
}

#[test]
fn a_link_above_the_source_repository_that_cant_be_resolved_is_reported_not_called_outside() {
    use std::os::unix::fs::PermissionsExt;
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted.target("AGENTS.md");
    // `<roots>/alias` leads into a folder that can't be entered.
    let roots = rooted.root.parent().unwrap();
    let locked = roots.join("locked");
    fs::create_dir(&locked).unwrap();
    std::os::unix::fs::symlink("locked/factory", roots.join("alias")).unwrap();
    rooted.tracked_link(
        arg(&roots.join("alias/workspace/AGENTS.md")),
        "through-locked.md",
    );
    rooted.json(&["root-link", "create"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let report = rooted.json(&["root-link", "check"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        findings(&report),
        [rooted.in_source("cannot-inspect", "through-locked.md")]
    );
}

#[test]
fn a_tracked_link_in_a_merge_conflict_is_reported_once() {
    use crate::support::git;
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted
        .target("AGENTS.md")
        .tracked_link("gone.md", "conflicted.md");
    git(&rooted.source, &["commit", "-q", "-m", "link"]);
    git(&rooted.source, &["checkout", "-q", "-b", "other"]);
    fs::remove_file(rooted.source.join("conflicted.md")).unwrap();
    std::os::unix::fs::symlink("other-gone.md", rooted.source.join("conflicted.md")).unwrap();
    git(&rooted.source, &["commit", "-q", "-am", "other"]);
    git(&rooted.source, &["checkout", "-q", "main"]);
    fs::remove_file(rooted.source.join("conflicted.md")).unwrap();
    std::os::unix::fs::symlink("main-gone.md", rooted.source.join("conflicted.md")).unwrap();
    git(&rooted.source, &["commit", "-q", "-am", "main"]);
    // The merge stops on the conflict, leaving the link at three stages.
    let merged = std::process::Command::new("git")
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args(["merge", "-q", "other"])
        .current_dir(&rooted.source)
        .output()
        .unwrap();
    assert!(!merged.status.success());
    rooted.json(&["root-link", "create"]);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [rooted.in_source("tracked-link-broken", "conflicted.md")]
    );
}

/// The `(word, path)` of an `invalid-entry` about the Root Link List itself, for an entry whose
/// root path can't be used.
fn invalid_in_list(rooted: &Rooted) -> (String, String) {
    (
        "invalid-entry".to_owned(),
        arg(&rooted.source.join("root-links.json")).to_owned(),
    )
}

/// The messages of every finding with this word.
fn messages_of(report: &Value, word: &str) -> Vec<String> {
    report["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|finding| finding["word"] == word)
        .map(|finding| finding["message"].as_str().unwrap().to_owned())
        .collect()
}

#[test]
fn a_path_that_is_absolute_empty_holds_a_nul_or_leads_outside_its_folder_is_an_invalid_entry() {
    let rooted = Rooted::new(
        r#"{
          "/etc/a.md": "AGENTS.md",
          "": "AGENTS.md",
          "./.": "AGENTS.md",
          "../up.md": "AGENTS.md",
          "deep/../../up.md": "AGENTS.md",
          "b.md": "/etc/passwd",
          "c.md": "",
          "d.md": "../AGENTS.md",
          "e.md": "docs/../../workspace/AGENTS.md",
          "f.md": "docs/../AGENTS.md",
          "g/../g.md": "AGENTS.md",
          "h.md": "AGENTS\u0000.md"
        }"#,
    );
    rooted.target("AGENTS.md").target("docs/a.md");
    let before = snapshot(&rooted.root);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(snapshot(&rooted.root), before);
    let mut found_now = findings(&report);
    found_now.sort();
    let mut expected = vec![
        found("invalid-entry", &rooted, "b.md"),
        found("invalid-entry", &rooted, "c.md"),
        found("invalid-entry", &rooted, "d.md"),
        found("invalid-entry", &rooted, "e.md"),
        found("invalid-entry", &rooted, "h.md"),
        // Plain once `..` is taken lexically.
        found("root-link-missing", &rooted, "f.md"),
        found("root-link-missing", &rooted, "g.md"),
    ];
    expected.extend(std::iter::repeat_n(invalid_in_list(&rooted), 5));
    expected.sort();
    assert_eq!(found_now, expected);
    let messages = messages_of(&report, "invalid-entry").join("\n");
    for reason in [
        "its root path is absolute",
        "its root path is empty",
        "its root path leads outside its folder",
        "its target is absolute",
        "its target is empty",
        "its target leads outside its folder",
        "its target is not usable as a path",
    ] {
        assert!(messages.contains(reason), "{reason}: {messages}");
    }
    let message = blocked(&rooted);
    assert_eq!(message.matches("invalid-entry: ").count(), 10, "{message}");
}

#[test]
fn a_target_that_doesnt_exist_leads_outside_or_isnt_a_string_is_an_invalid_entry() {
    let rooted = Rooted::new(
        r#"{
          "gone.md": "gone.md",
          "out.md": "out/AGENTS.md",
          "number.md": 7,
          "object.md": {"target": "AGENTS.md"},
          "AGENTS.md": "AGENTS.md"
        }"#,
    );
    rooted.target("AGENTS.md");
    // Inside the Source Repository as written, outside it once followed.
    std::os::unix::fs::symlink("../elsewhere", rooted.source.join("out")).unwrap();
    fs::create_dir(rooted.root.join("elsewhere")).unwrap();
    fs::write(rooted.root.join("elsewhere/AGENTS.md"), "mine").unwrap();
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [
            found("root-link-missing", &rooted, "AGENTS.md"),
            found("invalid-entry", &rooted, "gone.md"),
            found("invalid-entry", &rooted, "number.md"),
            found("invalid-entry", &rooted, "object.md"),
            found("invalid-entry", &rooted, "out.md"),
        ]
    );
    let messages = messages_of(&report, "invalid-entry").join("\n");
    for reason in [
        "its target doesn't exist",
        "its target leads outside the Source Repository",
        "its target is not a string",
    ] {
        assert!(messages.contains(reason), "{reason}: {messages}");
    }
    let message = blocked(&rooted);
    assert_eq!(message.matches("invalid-entry: ").count(), 4, "{message}");
    assert!(!rooted.root.join("AGENTS.md").exists());
}

#[test]
fn a_root_path_that_repeats_or_lies_inside_another_ignoring_case_is_an_invalid_entry() {
    let rooted = Rooted::new(
        r#"{
          "docs": "docs",
          "DOCS/a.md": "AGENTS.md",
          "Docs": "docs",
          "a": "AGENTS.md",
          "ab": "AGENTS.md",
          "a.md": "AGENTS.md",
          "a.md": "AGENTS.md"
        }"#,
    );
    rooted.target("AGENTS.md").target("docs/a.md");
    let report = rooted.json(&["root-link", "check"]);
    let mut found_now = findings(&report);
    found_now.sort();
    let mut expected = vec![
        // Names that only look alike are accepted.
        found("root-link-missing", &rooted, "a"),
        found("root-link-missing", &rooted, "a.md"),
        found("root-link-missing", &rooted, "ab"),
        found("root-link-missing", &rooted, "docs"),
        // Repeated exactly, as JSON allows.
        found("invalid-entry", &rooted, "a.md"),
        found("invalid-entry", &rooted, "DOCS/a.md"),
        found("invalid-entry", &rooted, "Docs"),
    ];
    expected.sort();
    assert_eq!(found_now, expected);
    let messages = messages_of(&report, "invalid-entry").join("\n");
    assert_eq!(
        messages.matches("repeats another entry's").count(),
        2,
        "{messages}"
    );
    assert!(
        messages.contains("lies inside docs, another entry's"),
        "{messages}"
    );
    blocked(&rooted);
}

#[test]
fn a_root_path_inside_a_repository_or_the_worktree_root_is_an_invalid_entry_and_not_searched() {
    let rooted = Rooted::new(
        r#"{
          "workspace": "AGENTS.md",
          "Workspace/b.md": "AGENTS.md",
          "shared/c.md": "AGENTS.md",
          ".forge-workspaces/workspace/d.md": "AGENTS.md",
          ".Forge-Workspaces": "AGENTS.md",
          "sharedness.md": "AGENTS.md"
        }"#,
    );
    rooted.target("AGENTS.md");
    repository(&rooted.root.join("shared"));
    rooted
        .world
        .person()
        .in_directory(&rooted.root)
        .run(&["project", "add", "shared", "shared"])
        .ok();
    // Links into the Source Repository in folders only invalid entries use: no Leftovers.
    let worktrees = rooted.root.join(".forge-workspaces/workspace");
    fs::create_dir_all(&worktrees).unwrap();
    std::os::unix::fs::symlink("../../workspace/AGENTS.md", worktrees.join("old.md")).unwrap();
    std::os::unix::fs::symlink("../workspace/AGENTS.md", rooted.root.join("shared/old.md"))
        .unwrap();
    let before = snapshot(&rooted.root);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(snapshot(&rooted.root), before);
    let mut found_now = findings(&report);
    found_now.sort();
    let mut expected = vec![
        found("invalid-entry", &rooted, "workspace"),
        found("invalid-entry", &rooted, "Workspace/b.md"),
        found("invalid-entry", &rooted, "shared/c.md"),
        found("invalid-entry", &rooted, ".forge-workspaces/workspace/d.md"),
        found("invalid-entry", &rooted, ".Forge-Workspaces"),
        found("root-link-missing", &rooted, "sharedness.md"),
    ];
    expected.sort();
    assert_eq!(found_now, expected);
    let messages = messages_of(&report, "invalid-entry").join("\n");
    for reason in [
        "its root path lies inside the Source Repository",
        "its root path lies inside the Repository of the Project shared",
        "its root path lies inside the Worktree Root",
    ] {
        assert!(messages.contains(reason), "{reason}: {messages}");
    }
    let message = blocked(&rooted);
    assert_eq!(message.matches("invalid-entry: ").count(), 5, "{message}");
}

#[test]
fn a_target_that_cant_be_followed_is_reported_as_cannot_inspect_not_invalid() {
    use std::os::unix::fs::PermissionsExt;
    let rooted = Rooted::new(r#"{"a.md": "locked/a.md", "AGENTS.md": "AGENTS.md"}"#);
    rooted.target("AGENTS.md").target("locked/a.md");
    let locked = rooted.source.join("locked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let report = rooted.json(&["root-link", "check"]);
    // Not `blocked`, whose snapshot can't look into the locked folder either.
    let message = rooted
        .world
        .person()
        .in_directory(&rooted.root)
        .run(&["root-link", "create", "--json"])
        .refused_json(1, "root-links-blocked");
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert!(!rooted.root.join("AGENTS.md").exists());
    let mut found_now = findings(&report);
    found_now.sort();
    assert_eq!(
        found_now,
        [
            rooted.in_source("cannot-inspect", "locked/a.md"),
            found("root-link-missing", &rooted, "AGENTS.md"),
        ]
    );
    assert!(
        message_of(&report, "cannot-inspect").contains("Permission denied"),
        "{report}"
    );
    assert!(message.contains("cannot-inspect: "), "{message}");
}

#[test]
fn a_link_whose_destination_cant_be_resolved_is_reported_as_cannot_inspect_not_in_the_way() {
    use std::os::unix::fs::PermissionsExt;
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md", "loop.md": "AGENTS.md"}"#);
    rooted.target("AGENTS.md");
    // Outside the root, so that the root can still be looked at to show nothing was written.
    let locked = rooted.root.parent().unwrap().join("locked");
    fs::create_dir_all(locked.join("sub")).unwrap();
    std::os::unix::fs::symlink("../locked/sub/AGENTS.md", rooted.root.join("AGENTS.md")).unwrap();
    // A destination round a loop leads nowhere, so it is known not to be the target.
    std::os::unix::fs::symlink("round", rooted.root.join("round")).unwrap();
    std::os::unix::fs::symlink("round/AGENTS.md", rooted.root.join("loop.md")).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let report = rooted.json(&["root-link", "check"]);
    let blocked_message = blocked(&rooted);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    assert_eq!(
        findings(&report),
        [
            found("cannot-inspect", &rooted, "AGENTS.md"),
            found("in-the-way", &rooted, "loop.md"),
        ]
    );
    let message = message_of(&report, "cannot-inspect");
    assert!(message.contains("Permission denied"), "{message}");
    assert!(
        blocked_message.contains("cannot-inspect: "),
        "{blocked_message}"
    );
}

#[test]
fn an_unlisted_link_that_cant_be_followed_hides_no_other_leftover() {
    use std::os::unix::fs::PermissionsExt;
    let rooted = with_leftovers();
    let locked = rooted.root.join("locked");
    fs::create_dir_all(locked.join("sub")).unwrap();
    std::os::unix::fs::symlink("locked/sub/a.md", rooted.root.join("unknown.md")).unwrap();
    // A loop leads nowhere, so it is no Leftover and isn't mentioned.
    std::os::unix::fs::symlink("round", rooted.root.join("round")).unwrap();
    fs::remove_file(rooted.root.join("AGENTS.md")).unwrap();
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o000)).unwrap();
    let report = rooted.json(&["root-link", "check"]);
    let created = rooted.json(&["root-link", "create"]);
    fs::set_permissions(&locked, fs::Permissions::from_mode(0o755)).unwrap();
    let mut expected = the_leftovers(&rooted);
    expected.push(found("cannot-inspect", &rooted, "unknown.md"));
    expected.sort_by(|a, b| a.1.cmp(&b.1));
    let mut with_missing = expected.clone();
    with_missing.push(found("root-link-missing", &rooted, "AGENTS.md"));
    with_missing.sort_by(|a, b| a.1.cmp(&b.1));
    assert_eq!(findings(&report), with_missing);
    let message = message_of(&report, "cannot-inspect");
    assert!(message.contains("Permission denied"), "{message}");
    assert_eq!(
        created["made"],
        serde_json::json!([arg(&rooted.root.join("AGENTS.md"))])
    );
    assert_eq!(leftovers(&created), expected);
    assert!(rooted.root.join("unknown.md").symlink_metadata().is_ok());
}

#[test]
fn makes_root_links_whose_names_must_be_escaped_to_be_shown() {
    let rooted = Rooted::new(r#"{"é/a\nb": "docs", "docs": "docs"}"#);
    rooted.target("docs/a.md");
    let shown = rooted
        .world
        .person()
        .in_directory(&rooted.root)
        .run(&["root-link", "create"])
        .ok();
    let odd = rooted.root.join("\u{e9}/a\nb");
    assert!(
        shown.contains(&format!(
            "made {}\n",
            arg(&rooted.root.join("\u{e9}/a\\nb"))
        )),
        "{shown}"
    );
    assert_eq!(shown.lines().count(), 2, "{shown}");
    assert_eq!(fs::read_link(&odd).unwrap(), Path::new("../workspace/docs"));
    assert_eq!(
        fs::read_link(rooted.root.join("docs")).unwrap(),
        Path::new("workspace/docs")
    );
    // The JSON answer gives the path as it is, unescaped.
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(findings(&report), []);
    fs::remove_file(&odd).unwrap();
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(
        findings(&report),
        [("root-link-missing".to_owned(), arg(&odd).to_owned())]
    );
}

#[test]
fn the_commands_run_from_a_folder_reached_through_a_link() {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted.target("AGENTS.md");
    let elsewhere = rooted.root.parent().unwrap().join("elsewhere");
    fs::create_dir(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&rooted.root, elsewhere.join("factory")).unwrap();
    let person = rooted.world.person();
    for through in [
        elsewhere.join("factory"),
        elsewhere.join("factory/workspace"),
    ] {
        let report = person
            .clone()
            .in_directory(&through)
            .json(&["root-link", "check"]);
        assert_eq!(report["workspace"], "factory");
        assert_eq!(
            findings(&report),
            [found("root-link-missing", &rooted, "AGENTS.md")]
        );
    }
    let created = person
        .in_directory(elsewhere.join("factory"))
        .json(&["root-link", "create"]);
    assert_eq!(
        created["made"],
        serde_json::json!([arg(&rooted.root.join("AGENTS.md"))])
    );
    assert_eq!(
        fs::read_link(rooted.root.join("AGENTS.md")).unwrap(),
        Path::new("workspace/AGENTS.md")
    );
    assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 1);
}

#[test]
fn a_root_link_written_through_a_linked_folder_is_correct() {
    let rooted = Rooted::new(r#"{"AGENTS.md": "AGENTS.md"}"#);
    rooted.target("AGENTS.md");
    // Outside the root, so that it is no Leftover.
    let roots = rooted.root.parent().unwrap();
    std::os::unix::fs::symlink("factory/workspace", roots.join("alias")).unwrap();
    std::os::unix::fs::symlink("../alias/AGENTS.md", rooted.root.join("AGENTS.md")).unwrap();
    let before = snapshot(&rooted.root);
    let report = rooted.json(&["root-link", "check"]);
    assert_eq!(findings(&report), []);
    let created = rooted.json(&["root-link", "create"]);
    assert_eq!(created["made"], serde_json::json!([]));
    assert_eq!(snapshot(&rooted.root), before);
}
