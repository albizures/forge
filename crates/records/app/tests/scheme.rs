//! The Record Scheme module, driven through its public interface: parsing Scheme files,
//! checking a new version against the earlier ones, writing canonical forms and querying.
use forge_records_app::{
    RecordRelationshipKind, RecordType,
    scheme::{
        Behaviour, Capability, DEFAULT_1_JSON, DEFAULT_1_TOML, PairScope, ProjectCount, ReadyGroup,
        SchemeDefinition, parse,
    },
};

fn named(name: &str) -> RecordType {
    RecordType::new(name).unwrap()
}

fn kind(name: &str) -> RecordRelationshipKind {
    RecordRelationshipKind::new(name).unwrap()
}

/// The (word, location) of every problem `text` has, in order.
fn problems(text: &str) -> Vec<(String, String)> {
    parse(text)
        .unwrap_err()
        .iter()
        .map(|problem| (problem.word.as_str().to_owned(), problem.location.clone()))
        .collect()
}

fn one(word: &str, location: &str) -> Vec<(String, String)> {
    vec![(word.to_owned(), location.to_owned())]
}

#[test]
fn a_bare_type_takes_every_default() {
    let scheme = parse("scheme = \"default\"\n[types.bug]\n").unwrap();
    assert_eq!(scheme.name(), "default");
    let bug = scheme.record_type(&named("bug")).unwrap();
    assert!(bug.capabilities().is_empty());
    assert_eq!(bug.projects(), ProjectCount::Any);
    assert_eq!(bug.ready(), ReadyGroup::Work);
    assert!(!bug.draft());
    assert!(!bug.parent_required());
    assert!(scheme.record_type(&named("task")).is_none());
}

#[test]
fn every_setting_is_read() {
    let scheme = parse(
        r#"
scheme = "default"
[types.spec]
projects = "one"
ready = "planning"
draft = true
capabilities = ["findings", "checks"]
[types.task]
projects = "at-most-one"
ready = "hitl"
parent-required = true
capabilities = ["checkout"]
[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "task", to = "spec" }]
"#,
    )
    .unwrap();
    let spec = scheme.record_type(&named("spec")).unwrap();
    assert_eq!(spec.projects(), ProjectCount::One);
    assert_eq!(spec.ready(), ReadyGroup::Planning);
    assert!(spec.draft() && !spec.parent_required());
    assert!(spec.has(Capability::Checks) && spec.has(Capability::Findings));
    assert!(!spec.has(Capability::Checkout));
    let task = scheme.record_type(&named("task")).unwrap();
    assert_eq!(task.projects(), ProjectCount::AtMostOne);
    assert_eq!(task.ready(), ReadyGroup::Hitl);
    assert!(task.parent_required() && !task.draft());
    assert_eq!(
        task.capabilities().iter().copied().collect::<Vec<_>>(),
        [Capability::Checkout]
    );
    assert_eq!(scheme.type_names().collect::<Vec<_>>(), ["spec", "task"]);
}

#[test]
fn unknown_keys_are_refused_where_they_stand() {
    assert_eq!(
        problems("scheme = \"default\"\nversion = 2\n[types.bug]\ncolour = \"red\"\n"),
        [
            ("unknown-key".to_owned(), "version".to_owned()),
            ("unknown-key".to_owned(), "types.bug.colour".to_owned()),
        ]
    );
    assert_eq!(
        problems(
            "scheme = \"default\"\n[types.bug]\n[kinds.k]\nbehaviour = \"group\"\nsize = 1\n\
             pairs = [{ from = \"bug\", to = \"bug\", weight = 1 }]\n"
        ),
        [
            ("unknown-key".to_owned(), "kinds.k.size".to_owned()),
            (
                "unknown-key".to_owned(),
                "kinds.k.pairs[0].weight".to_owned()
            ),
        ]
    );
}

#[test]
fn relink_belongs_to_tree_pairs_and_scope_to_prerequisite_pairs() {
    let refused = r#"
scheme = "default"
[types.bug]
[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "bug", to = "bug", relink = true, scope = "within" }]
[kinds.waits-for]
behaviour = "prerequisite"
pairs = [{ from = "bug", to = "bug", scope = "within", relink = true }]
[kinds.part-of]
behaviour = "group"
pairs = [{ from = "bug", to = "bug", relink = false }]
"#;
    assert_eq!(
        problems(refused),
        [
            (
                "unknown-key".to_owned(),
                "kinds.child-of.pairs[0].scope".to_owned()
            ),
            (
                "unknown-key".to_owned(),
                "kinds.waits-for.pairs[0].relink".to_owned()
            ),
            (
                "unknown-key".to_owned(),
                "kinds.part-of.pairs[0].relink".to_owned()
            ),
        ]
    );
    let scheme = parse(
        r#"
scheme = "default"
[types.bug]
[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "bug", to = "bug", relink = true }]
[kinds.waits-for]
behaviour = "prerequisite"
pairs = [{ from = "bug", to = "bug", scope = "within" }]
"#,
    )
    .unwrap();
    let allowed = scheme.kinds_allowing(&named("bug"), &named("bug"));
    let tree = allowed.iter().find(|k| k.name == "child-of").unwrap();
    assert!(tree.relink);
    let prerequisite = allowed.iter().find(|k| k.name == "waits-for").unwrap();
    assert_eq!(prerequisite.scope, PairScope::Within);
}

#[test]
fn invalid_values_are_refused() {
    let text = r#"
scheme = 1
[types.bug]
projects = "two"
ready = true
draft = "yes"
parent-required = 1
capabilities = ["comments"]
[types.Bad_Name]
[kinds.k]
behaviour = "sideways"
pairs = [{ from = "bug", to = 3 }]
"#;
    assert_eq!(
        problems(text),
        [
            ("invalid-value".to_owned(), "scheme".to_owned()),
            ("invalid-value".to_owned(), "types.bug.projects".to_owned()),
            ("invalid-value".to_owned(), "types.bug.ready".to_owned()),
            ("invalid-value".to_owned(), "types.bug.draft".to_owned()),
            (
                "invalid-value".to_owned(),
                "types.bug.parent-required".to_owned()
            ),
            (
                "invalid-value".to_owned(),
                "types.bug.capabilities".to_owned()
            ),
            ("invalid-value".to_owned(), "types.Bad_Name".to_owned()),
            ("invalid-value".to_owned(), "kinds.k.behaviour".to_owned()),
            ("invalid-value".to_owned(), "kinds.k.pairs[0].to".to_owned()),
        ]
    );
}

#[test]
fn missing_keys_are_named() {
    assert_eq!(problems("[types.bug]\n"), one("missing-key", "scheme"));
    assert_eq!(
        problems("scheme = \"default\"\n"),
        one("missing-key", "types")
    );
    assert_eq!(
        problems("scheme = \"default\"\n[types]\n"),
        one("missing-key", "types")
    );
    assert_eq!(
        problems("scheme = \"default\"\n[types.bug]\n[kinds.k]\npairs = [{ to = \"bug\" }]\n"),
        [
            ("missing-key".to_owned(), "kinds.k.behaviour".to_owned()),
            ("missing-key".to_owned(), "kinds.k.pairs[0].from".to_owned()),
        ]
    );
    assert_eq!(
        problems("scheme = \"default\"\n[types.bug]\n[kinds.k]\nbehaviour = \"origin\"\n"),
        one("missing-key", "kinds.k.pairs")
    );
}

#[test]
fn the_only_scheme_is_default() {
    assert_eq!(
        problems("scheme = \"board\"\n[types.bug]\n"),
        one("wrong-scheme-name", "scheme")
    );
}

#[test]
fn a_pair_names_declared_types_or_any() {
    let text = r#"
scheme = "default"
[types.bug]
[kinds.child-of]
behaviour = "tree"
pairs = [
  { from = "bug", to = "*" },
  { from = "bug", to = "epic" },
  { from = "story", to = "bug" },
]
"#;
    let refused = parse(text).unwrap_err();
    assert_eq!(
        refused.iter().map(ToString::to_string).collect::<Vec<_>>(),
        [
            "undeclared-type kinds.child-of.pairs[1].to \"epic\" is not a Record Type of this Scheme",
            "undeclared-type kinds.child-of.pairs[2].from \"story\" is not a Record Type of this Scheme",
        ]
    );
}

#[test]
fn a_kind_may_not_share_a_types_name() {
    let text = r#"
scheme = "default"
[types.initiative]
[kinds.initiative]
behaviour = "group"
pairs = [{ from = "*", to = "epic" }]
"#;
    assert_eq!(
        problems(text),
        [
            ("name-clash".to_owned(), "kinds.initiative".to_owned()),
            (
                "undeclared-type".to_owned(),
                "kinds.initiative.pairs[0].to".to_owned()
            ),
        ]
    );
    let refused = parse(text).unwrap_err();
    assert_eq!(
        refused.iter().next().unwrap().to_string(),
        "name-clash kinds.initiative is also the name of a Record Type of this Scheme"
    );
}

#[test]
fn a_scheme_has_at_most_one_prerequisite_kind() {
    let text = r#"
scheme = "default"
[types.bug]
[kinds.waits-for]
behaviour = "prerequisite"
pairs = [{ from = "bug", to = "bug" }]
[kinds.blocked-by]
behaviour = "prerequisite"
pairs = [{ from = "bug", to = "bug" }]
"#;
    assert_eq!(
        problems(text),
        one("second-prerequisite-kind", "kinds.blocked-by.behaviour")
    );
}

#[test]
fn a_parent_required_type_must_be_a_tree_child() {
    let text = r#"
scheme = "default"
[types.note]
parent-required = true
[types.page]
[kinds.part-of]
behaviour = "group"
pairs = [{ from = "note", to = "page" }]
[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "page", to = "note" }]
"#;
    assert_eq!(
        problems(text),
        one("parent-required-without-tree", "types.note.parent-required")
    );
    assert!(parse(&text.replace("from = \"page\"", "from = \"*\"")).is_ok());
}

#[test]
fn several_problems_are_reported_together() {
    let text = r#"
scheme = "board"
[types.bug]
colour = "red"
[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "bug", to = "epic" }]
"#;
    assert_eq!(
        problems(text),
        [
            ("wrong-scheme-name".to_owned(), "scheme".to_owned()),
            ("unknown-key".to_owned(), "types.bug.colour".to_owned()),
            (
                "undeclared-type".to_owned(),
                "kinds.child-of.pairs[0].to".to_owned()
            ),
        ]
    );
}

#[test]
fn a_partly_broken_type_or_pair_is_still_cross_checked() {
    let text = r#"
scheme = "default"
[types.bug]
colour = "red"
parent-required = true
[types.task]
[kinds.part-of]
behaviour = "group"
pairs = [{ from = "task", to = "epic", relink = true }]
"#;
    let found = |word: &str, location: &str| (word.to_owned(), location.to_owned());
    assert_eq!(
        problems(text),
        [
            found("unknown-key", "types.bug.colour"),
            found("unknown-key", "kinds.part-of.pairs[0].relink"),
            found("undeclared-type", "kinds.part-of.pairs[0].to"),
            found("parent-required-without-tree", "types.bug.parent-required"),
        ]
    );
}

#[test]
fn a_cross_check_is_skipped_only_when_what_it_needs_is_unreadable() {
    let text = r#"
scheme = "default"
[types.bug]
parent-required = true
[types.epic]
[kinds.child-of]
behaviour = "tre"
pairs = [{ from = "bug", to = "epic" }]
"#;
    assert_eq!(
        problems(text),
        one("invalid-value", "kinds.child-of.behaviour")
    );
    let broken_from = text
        .replace("\"tre\"", "\"tree\"")
        .replace("from = \"bug\"", "from = 3");
    assert_eq!(
        problems(&broken_from),
        one("invalid-value", "kinds.child-of.pairs[0].from")
    );
    let broken_to = text
        .replace("\"tre\"", "\"tree\"")
        .replace("to = \"epic\"", "to = 3");
    assert_eq!(
        problems(&broken_to),
        one("invalid-value", "kinds.child-of.pairs[0].to")
    );
}

#[test]
fn a_syntax_error_is_reported_alone_with_its_line_and_column() {
    let refused = parse("scheme = \"board\"\n[types.bug]\ncolour = = 1\n").unwrap_err();
    let problems: Vec<_> = refused.iter().collect();
    assert_eq!(problems.len(), 1);
    assert_eq!(problems[0].word.as_str(), "invalid-value");
    assert_eq!(problems[0].location, "3:10");
    assert!(
        problems[0].message.starts_with("is not TOML"),
        "{}",
        problems[0].message
    );
}

const BUGS: &str = r#"
scheme = "default"
[types.bug]
[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "bug", to = "bug" }]
"#;

#[test]
fn a_file_matching_the_current_version_is_unchanged() {
    let first = parse(BUGS).unwrap();
    // Comments, key order and written defaults do not count.
    let same = parse(
        "# mine\nscheme = \"default\"\n[kinds.child-of]\npairs = [{ to = \"bug\", from = \"bug\" }]\n\
         behaviour = \"tree\"\n[types.bug]\nprojects = \"any\"\n",
    )
    .unwrap();
    let refused = same
        .check_follows(std::slice::from_ref(&first))
        .unwrap_err();
    assert_eq!(
        (refused.code, refused.message.as_str()),
        ("scheme-unchanged", "matches default@1")
    );
}

#[test]
fn an_older_versions_file_registers_again() {
    let first = parse(BUGS).unwrap();
    let second = parse(&BUGS.replace("[types.bug]", "[types.bug]\ndraft = true")).unwrap();
    assert!(first.check_follows(&[first.clone(), second]).is_ok());
}

#[test]
fn a_kind_keeps_its_behaviour_across_every_earlier_version() {
    let first = parse(BUGS).unwrap();
    let second = parse("scheme = \"default\"\n[types.bug]\n").unwrap();
    let third = parse(&BUGS.replace("\"tree\"", "\"group\"")).unwrap();
    let refused = third.check_follows(&[first, second]).unwrap_err();
    assert_eq!(refused.code, "scheme-refused");
    let problems: Vec<_> = refused.problems.iter().map(ToString::to_string).collect();
    assert_eq!(
        problems,
        [
            "kind-behaviour-changed kinds.child-of.behaviour child-of is tree in default@1, and a \
          Kind keeps its Behaviour"
        ]
    );
}

const SMALL: &str = r#"
scheme = "default"
[types.task]
capabilities = ["checkout", "checks"]
[types.spec]
draft = true
[kinds.waits-for]
behaviour = "prerequisite"
pairs = [{ from = "task", to = "task" }]
[kinds.child-of]
behaviour = "tree"
pairs = [{ from = "task", to = "spec" }, { from = "*", to = "task", relink = true }]
[kinds.generated-by]
behaviour = "origin"
pairs = [{ from = "*", to = "*" }]
"#;

#[test]
fn the_canonical_toml_writes_every_default() {
    let shown = parse(SMALL).unwrap().to_canonical_toml();
    assert_eq!(
        shown,
        r#"scheme = "default"

[types.spec]
capabilities = []
projects = "any"
ready = "work"
draft = true
parent-required = false

[types.task]
capabilities = ["checks", "checkout"]
projects = "any"
ready = "work"
draft = false
parent-required = false

[kinds.child-of]
behaviour = "tree"
pairs = [
  { from = "*", to = "task", relink = true },
  { from = "task", to = "spec", relink = false },
]

[kinds.generated-by]
behaviour = "origin"
pairs = [
  { from = "*", to = "*" },
]

[kinds.waits-for]
behaviour = "prerequisite"
pairs = [
  { from = "task", to = "task", scope = "any" },
]
"#
    );
    assert_eq!(parse(&shown).unwrap(), parse(SMALL).unwrap());
}

#[test]
fn the_canonical_json_writes_every_default() {
    let scheme = parse(
        "scheme = \"default\"\n[types.bug]\n[kinds.waits-for]\n\
                        behaviour = \"prerequisite\"\npairs = [{ from = \"bug\", to = \"*\" }]\n",
    )
    .unwrap();
    let json: serde_json::Value = serde_json::from_str(&scheme.to_canonical_json()).unwrap();
    assert_eq!(
        json,
        serde_json::json!({
            "scheme": "default",
            "types": {"bug": {
                "capabilities": [], "projects": "any", "ready": "work",
                "draft": false, "parent-required": false
            }},
            "kinds": {"waits-for": {
                "behaviour": "prerequisite",
                "pairs": [{"from": "bug", "to": "*", "scope": "any"}]
            }}
        })
    );
    assert_eq!(
        SchemeDefinition::from_canonical_json(&scheme.to_canonical_json()).unwrap(),
        scheme
    );
}

#[test]
fn the_bundled_default_1_toml_is_the_frozen_json() {
    let frozen = SchemeDefinition::from_canonical_json(DEFAULT_1_JSON).unwrap();
    assert_eq!(parse(DEFAULT_1_TOML).unwrap(), frozen);
    assert_eq!(frozen.to_canonical_json(), DEFAULT_1_JSON);
    assert_eq!(SchemeDefinition::default_1(), frozen);
}

/// The spec's `default@1` table, written out independently of the bundled files.
#[test]
fn default_1_holds_todays_six_types() {
    let scheme = SchemeDefinition::default_1();
    let both = [Capability::Checks, Capability::Findings];
    for (name, projects, ready, draft, parent_required, checkout) in [
        (
            "generic",
            ProjectCount::Any,
            ReadyGroup::Never,
            false,
            false,
            false,
        ),
        (
            "spec",
            ProjectCount::One,
            ReadyGroup::Planning,
            true,
            false,
            false,
        ),
        (
            "task",
            ProjectCount::AtMostOne,
            ReadyGroup::Work,
            false,
            false,
            true,
        ),
        (
            "wayfinder",
            ProjectCount::Any,
            ReadyGroup::Planning,
            false,
            false,
            false,
        ),
        (
            "grilling",
            ProjectCount::Any,
            ReadyGroup::Hitl,
            false,
            true,
            false,
        ),
        (
            "initiative",
            ProjectCount::Any,
            ReadyGroup::Planning,
            false,
            false,
            false,
        ),
    ] {
        let found = scheme.record_type(&named(name)).unwrap();
        assert_eq!(found.projects(), projects, "{name}");
        assert_eq!(found.ready(), ready, "{name}");
        assert_eq!(found.draft(), draft, "{name}");
        assert_eq!(found.parent_required(), parent_required, "{name}");
        assert!(both.iter().all(|c| found.has(*c)), "{name}");
        assert_eq!(found.has(Capability::Checkout), checkout, "{name}");
    }
    assert_eq!(scheme.type_names().count(), 6);
}

/// The spec's `default@1` Kinds, written out independently of the bundled files.
#[test]
fn default_1_holds_todays_four_kinds() {
    let scheme = SchemeDefinition::default_1();
    assert_eq!(
        scheme.kind_names().collect::<Vec<_>>(),
        ["child-of", "generated-by", "part-of", "waits-for"]
    );
    let allowed = |from: &str, to: &str| -> Vec<(String, Behaviour, bool, PairScope)> {
        scheme
            .kinds_allowing(&named(from), &named(to))
            .into_iter()
            .map(|k| (k.name.to_owned(), k.behaviour, k.relink, k.scope))
            .collect()
    };
    let origin = (
        "generated-by".to_owned(),
        Behaviour::Origin,
        false,
        PairScope::Any,
    );
    let tree = |relink| {
        (
            "child-of".to_owned(),
            Behaviour::Tree,
            relink,
            PairScope::Any,
        )
    };
    let wait = |scope| {
        (
            "waits-for".to_owned(),
            Behaviour::Prerequisite,
            false,
            scope,
        )
    };
    let group = (
        "part-of".to_owned(),
        Behaviour::Group,
        false,
        PairScope::Any,
    );
    assert_eq!(allowed("task", "spec"), [tree(false), origin.clone()]);
    assert_eq!(allowed("task", "wayfinder"), [tree(false), origin.clone()]);
    assert_eq!(
        allowed("grilling", "wayfinder"),
        [tree(false), origin.clone()]
    );
    assert_eq!(allowed("generic", "generic"), [tree(true), origin.clone()]);
    assert_eq!(allowed("generic", "task"), [tree(true), origin.clone()]);
    assert_eq!(
        allowed("task", "task"),
        [origin.clone(), wait(PairScope::Any)]
    );
    assert_eq!(
        allowed("spec", "spec"),
        [origin.clone(), wait(PairScope::Any)]
    );
    assert_eq!(
        allowed("task", "grilling"),
        [origin.clone(), wait(PairScope::Within)]
    );
    assert_eq!(
        allowed("spec", "initiative"),
        [origin.clone(), group.clone()]
    );
    assert_eq!(allowed("wayfinder", "initiative"), [origin.clone(), group]);
    assert_eq!(allowed("initiative", "spec"), [origin]);
    assert_eq!(
        scheme.kind(&kind("waits-for")).unwrap().behaviour(),
        Behaviour::Prerequisite
    );
    assert!(scheme.kind(&kind("parent-child")).is_none());
}

mod round_trip {
    use forge_records_app::scheme::parse;
    use proptest::{collection, option, prelude::*, sample};
    use std::fmt::Write as _;

    const TYPES: [&str; 4] = ["bug", "task", "epic-2", "note"];
    const KINDS: [&str; 3] = ["child-of", "waits-for", "seen-in"];
    const BEHAVIOURS: [&str; 4] = ["tree", "prerequisite", "group", "origin"];

    /// A type's settings, each written only when present.
    type TypeSettings = (
        Option<Vec<&'static str>>,
        Option<&'static str>,
        Option<&'static str>,
        Option<bool>,
        Option<bool>,
    );

    fn type_settings() -> impl Strategy<Value = TypeSettings> {
        (
            option::of(sample::subsequence(
                vec!["checkout", "findings", "checks"],
                0..=3,
            )),
            option::of(sample::select(vec!["any", "at-most-one", "one"])),
            option::of(sample::select(vec!["work", "hitl", "planning", "never"])),
            option::of(any::<bool>()),
            option::of(any::<bool>()),
        )
    }

    /// A pair as indices into the declared types (the last index meaning `*`), and its setting.
    type PairPlan = (usize, usize, Option<bool>, Option<bool>);

    fn kind_plan() -> impl Strategy<Value = (usize, Vec<PairPlan>)> {
        (
            0..4usize,
            collection::vec(
                (
                    0..5usize,
                    0..5usize,
                    option::of(any::<bool>()),
                    option::of(any::<bool>()),
                ),
                1..5,
            ),
        )
    }

    /// A valid Scheme file with settings written or left out at random, in a random order.
    fn scheme_file() -> impl Strategy<Value = String> {
        (
            collection::vec(type_settings(), 1..=4),
            collection::vec(kind_plan(), 0..=3),
        )
            .prop_map(|(types, kinds)| {
                let names = &TYPES[..types.len()];
                let end = |index: usize| names.get(index).copied().unwrap_or("*");
                let mut behaviours: Vec<&str> = Vec::new();
                let mut text = String::from("scheme = \"default\"\n");
                let mut kinds_text = String::new();
                let mut tree_children = Vec::new();
                for (index, (behaviour, pairs)) in kinds.iter().enumerate() {
                    let mut behaviour = BEHAVIOURS[*behaviour];
                    if behaviour == "prerequisite" && behaviours.contains(&"prerequisite") {
                        behaviour = "group";
                    }
                    behaviours.push(behaviour);
                    let _ = write!(
                        kinds_text,
                        "\n[kinds.{}]\nbehaviour = \"{behaviour}\"\npairs = [\n",
                        KINDS[index]
                    );
                    let mut seen = Vec::new();
                    for (from, to, relink, within) in pairs {
                        let (from, to) = (end(*from), end(*to));
                        if seen.contains(&(from, to)) {
                            continue;
                        }
                        seen.push((from, to));
                        if behaviour == "tree" {
                            tree_children.push(from);
                        }
                        let setting = match (behaviour, relink, within) {
                            ("tree", Some(relink), _) => format!(", relink = {relink}"),
                            ("prerequisite", _, Some(true)) => ", scope = \"within\"".to_owned(),
                            ("prerequisite", _, Some(false)) => ", scope = \"any\"".to_owned(),
                            _ => String::new(),
                        };
                        let _ = writeln!(
                            kinds_text,
                            "  {{ to = \"{to}\", from = \"{from}\"{setting} }},"
                        );
                    }
                    kinds_text.push_str("]\n");
                }
                for (name, (capabilities, projects, ready, draft, parent_required)) in
                    names.iter().zip(&types)
                {
                    let _ = writeln!(text, "\n[types.{name}]");
                    if let Some(capabilities) = capabilities {
                        let quoted: Vec<_> =
                            capabilities.iter().map(|c| format!("\"{c}\"")).collect();
                        let _ = writeln!(text, "capabilities = [{}]", quoted.join(", "));
                    }
                    if let Some(projects) = projects {
                        let _ = writeln!(text, "projects = \"{projects}\"");
                    }
                    if let Some(ready) = ready {
                        let _ = writeln!(text, "ready = \"{ready}\"");
                    }
                    if let Some(draft) = draft {
                        let _ = writeln!(text, "draft = {draft}");
                    }
                    let can_require = tree_children.iter().any(|c| *c == "*" || c == name);
                    if let Some(required) = parent_required {
                        let _ = writeln!(text, "parent-required = {}", *required && can_require);
                    }
                }
                text + &kinds_text
            })
    }

    proptest! {
        #[test]
        fn parsing_the_shown_toml_gives_the_same_definition(text in scheme_file()) {
            let definition = parse(&text).unwrap_or_else(|problems| {
                panic!("the generated file is valid: {problems:?}\n{text}")
            });
            let shown = definition.to_canonical_toml();
            prop_assert_eq!(parse(&shown).unwrap(), definition);
        }
    }
}
