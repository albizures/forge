//! A Child between being stored and being able to run.
use crate::support::{Caller, FakeHerdr, Shell, Started, World, herdr::claude};

/// A Spawn of `fixer` whose shell is not at its prompt yet.
struct Hidden {
    world: World,
    shell: Shell,
    herdr: FakeHerdr,
    planner: Caller,
    spawning: Started,
}

impl Hidden {
    fn new() -> Self {
        let world = World::new();
        let shell = Shell::starting();
        let herdr = world.herdr_with(&shell);
        let planner = world.parent("planner");
        let spawning = planner.start_input(&["spawn", "claude", "--name", "fixer"], "Fix it.");
        herdr.until_asked("pane.process_info");
        Self {
            world,
            shell,
            herdr,
            planner,
            spawning,
        }
    }
}

#[test]
fn it_is_not_listed_and_takes_no_mail() {
    let Hidden {
        world,
        shell,
        herdr,
        planner,
        spawning,
    } = Hidden::new();
    let other = world.agent("other");
    let listed = world.person().run(&["agents"]).ok();
    assert!(!listed.contains("fixer"), "{listed}");
    let nobody = "refused: nobody is called fixer. forge-broker agents lists Names.\n";
    assert_eq!(world.person().run(&["agents", "fixer"]).failed(1), nobody);
    let refused = "refused: fixer is being spawned, and cannot be used yet.\n";
    assert_eq!(
        other.run_input(&["send", "fixer"], "Hello").failed(1),
        refused
    );
    assert_eq!(
        planner.run_input(&["send", "c1"], "Also").failed(1),
        refused
    );
    for takeover in ["--continue", "--replace"] {
        assert_eq!(
            world
                .claude("s9")
                .run(&["register", takeover, "fixer"])
                .failed(1),
            refused
        );
    }
    let retire = ["retire", "fixer", "--operator"];
    assert_eq!(world.person().run(&retire).failed(1), refused);
    let inbox = planner.run(&["inbox"]).ok();
    assert!(!inbox.contains("fixer"), "{inbox}");
    // Nor can its Conversation be used by its number.
    for command in [
        &["read", "c1"][..],
        &["read", "c1.1"],
        &["read", "c1", "--from", "1"],
        &["wait", "c1"],
        &["wait", "c1.1"],
    ] {
        assert_eq!(planner.run(command).failed(1), refused);
    }
    let person = world.person().run(&["read", "c1", "--operator"]).failed(1);
    assert_eq!(person, refused);
    // The Name is held all the same.
    let taken = world
        .claude("s9")
        .run(&["register", "--name", "fixer"])
        .failed(1);
    assert!(taken.starts_with("refused: fixer is taken"), "{taken}");
    assert!(herdr.params("agent.start").is_empty());

    shell.show_prompt();
    spawning.end().ok();
    planner.run(&["read", "c1.1"]).ok();
    assert_eq!(other.send("fixer", "Hello"), "c2.1");
    assert_eq!(planner.send("c1", "Also"), "c1.2");
    let inbox = planner.run(&["inbox"]).ok();
    assert!(inbox.contains("c1.1"), "{inbox}");
}

#[test]
fn it_shows_once_herdr_accepts_the_start() {
    let hidden = Hidden::new();
    hidden.herdr.start_nothing();
    hidden.shell.show_prompt();
    // Looked for only once herdr has accepted, and never seen.
    let asked = hidden.herdr.methods().len();
    hidden.herdr.until_asked_after("agent.list", asked);
    let shown = hidden.world.person().run(&["agents", "fixer"]).ok();
    assert!(
        shown.contains(": not known yet, as it is still being spawned\n"),
        "{shown}"
    );
    hidden.planner.send("fixer", "Also this");
    // Seen at last.
    let session = hidden.herdr.chosen_session();
    hidden.herdr.list([claude(&session, "w1:p7", "working")]);
    hidden.spawning.end().ok();
}

#[test]
fn a_child_that_acts_before_herdr_answers_gets_its_instructions() {
    for (arguments, command, expected) in [
        (
            &["spawn", "claude"][..],
            &["read", "c1"][..],
            "\n  Fix it.\n",
        ),
        (
            &["spawn", "claude", "--operator"],
            &["instructions"],
            "\n  Fix it.\n",
        ),
        (&["spawn", "claude"], &["inbox"], "c1.1"),
    ] {
        let world = World::new();
        let shell = Shell::at_prompt();
        let herdr = world.herdr_with(&shell);
        let planner = if arguments.contains(&"--operator") {
            world.operator()
        } else {
            world.parent("planner")
        };
        let held = herdr.hold("agent.start");
        let spawning = planner.start_input(arguments, "Fix it.");
        herdr.until_asked("agent.start");
        let child = world.child(&herdr);
        let read = child.run(command).ok();
        assert!(read.contains(expected), "{read}");
        // It is hidden no more, and started, while herdr has yet to answer.
        let name = herdr.params("tab.create").pop().unwrap()["label"].clone();
        let shown = world.person().run(&["agents", name.as_str().unwrap()]).ok();
        assert!(shown.contains(": started at "), "{shown}");
        drop(held);
        let spawned = spawning.end().ok();
        assert!(spawned.starts_with("started "), "{spawned}");
    }
}
