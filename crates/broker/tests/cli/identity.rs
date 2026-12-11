//! Which vendor and Session a caller is.
use crate::support::{Caller, World};

const CLAUDE: &str = "claude-code_2-1-333_agent";

fn vendor_of(world: &World, name: &str) -> String {
    let listed = world.person().run(&["participants", name]).ok();
    let row = listed.lines().nth(1).unwrap();
    row.split_whitespace().nth(1).unwrap().to_owned()
}

#[test]
fn a_pi_participant_with_inherited_claude_variables_is_pi() {
    let world = World::new();
    world
        .pi("pi-session")
        .env("CLAUDE_CODE_SESSION_ID", "claude-session")
        .run(&["register", "--name", "worker"])
        .ok();
    assert_eq!(vendor_of(&world, "worker"), "pi");
    // The Claude Session it inherited from is someone else.
    world
        .claude("claude-session")
        .run(&["register", "--name", "planner"])
        .ok();
    assert_eq!(vendor_of(&world, "planner"), "claude");
}

#[test]
fn a_claude_participant_with_inherited_pi_variables_is_claude() {
    let world = World::new();
    world
        .claude("claude-session")
        .env("PI_SESSION_ID", "pi-session")
        .run(&["register", "--name", "planner"])
        .ok();
    assert_eq!(vendor_of(&world, "planner"), "claude");
}

#[test]
fn equal_session_ids_of_two_vendors_are_two_participants() {
    let world = World::new();
    world
        .claude("same")
        .run(&["register", "--name", "one"])
        .ok();
    world.pi("same").run(&["register", "--name", "two"]).ok();
}

#[test]
fn a_missing_or_unrecognized_identity_is_refused() {
    let world = World::new();
    let person = || world.person();
    let agent = |value: &str| {
        person()
            .env("AI_AGENT", value)
            .env("CLAUDE_CODE_SESSION_ID", "s1")
            .env("PI_SESSION_ID", "s2")
    };
    let callers: Vec<(&str, Caller)> = vec![
        ("nothing", person()),
        ("session IDs only", agent("pi").without_env("AI_AGENT")),
        ("another vendor", agent("codex")),
        ("an empty vendor", agent("")),
        ("a longer pi", agent("pi-2")),
        ("another case", agent("PI")),
        ("claude without a version", agent("claude-code_agent")),
        ("claude with an empty version", agent("claude-code__agent")),
        ("claude not as an agent", agent("claude-code_2-1-333")),
        ("claude's variable missing", {
            agent(CLAUDE).without_env("CLAUDE_CODE_SESSION_ID")
        }),
        (
            "pi's variable missing",
            agent("pi").without_env("PI_SESSION_ID"),
        ),
        (
            "an empty session",
            agent(CLAUDE).env("CLAUDE_CODE_SESSION_ID", ""),
        ),
        (
            "a session with a newline",
            agent(CLAUDE).env("CLAUDE_CODE_SESSION_ID", "s1\ns2"),
        ),
    ];
    for (case, caller) in callers {
        let refused = caller.run(&["register", "--name", "planner"]).failed(5);
        assert!(refused.starts_with("no identity: "), "{case}: {refused}");
    }
    assert_eq!(
        world.person().run(&["participants"]).ok(),
        "no Participants are registered\n"
    );
}
