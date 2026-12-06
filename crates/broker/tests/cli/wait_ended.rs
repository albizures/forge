//! A `wait` on an Agent that Ended, or may have.
use crate::support::{Caller, FakeHerdr, Ran, World, herdr::claude};
use forge_broker::Limits;
use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

const SESSION: &str = "session-of-reviewer";

/// With these, a Session that is absent has Ended soon.
fn quick() -> Limits {
    Limits {
        absence: Duration::from_millis(30),
        check: Duration::from_millis(50),
        ..Limits::default()
    }
}

/// A planner outside herdr that asked a reviewer, whom herdr shows.
fn asked(world: &World) -> (FakeHerdr, Caller, Caller) {
    let herdr = world.herdr();
    herdr.list([claude(SESSION, "w1:p1", "working")]);
    let reviewer = world.agent_in_herdr("reviewer");
    let planner = world.agent("planner");
    planner.request("reviewer", "Review it.");
    reviewer.run(&["read", "c1"]).ok();
    (herdr, planner, reviewer)
}

/// Replaces the time after these words.
fn untimed(text: &str, before: &str) -> String {
    let (start, rest) = text
        .split_once(before)
        .unwrap_or_else(|| panic!("no {before}: {text}"));
    let end = rest.find([')', '.']).unwrap();
    assert!(rest[..end].contains(':'), "{text}");
    format!("{start}{before}TIME{}", &rest[end..])
}

#[track_caller]
fn assert_ended(ran: &Ran) {
    assert_eq!((ran.code, ran.stderr.as_str()), (4, ""), "{ran:?}");
    assert_eq!(
        untimed(&ran.stdout, "last seen "),
        "ended-without-reply: reviewer Ended before answering c1.1 (last seen TIME). A late Reply is still possible.\n\
         next: tell your user. Waiting on c1.1 again returns at once; leave it out.\n"
    );
}

#[test]
fn it_is_reported_at_once_and_on_every_rerun() {
    let world = World::with_limits(quick());
    let (herdr, planner, _) = asked(&world);
    let wait = planner.start(&["wait", "c1.1"]);
    world.until_waiting("planner", true);
    herdr.list([]);
    assert_ended(&wait.end());
    for _ in 0..2 {
        assert_ended(&planner.run(&["wait", "c1.1"]));
    }
    drop(herdr);
    assert_ended(&planner.run(&["wait", "c1.1"]));
}

#[test]
fn it_is_not_reported_on_less_evidence() {
    let world = World::with_limits(Limits {
        absence: Duration::from_secs(600),
        ..quick()
    });
    let (herdr, planner, _) = asked(&world);
    herdr.list([]);
    let before = herdr.requests();
    let ran = planner.run(&["wait", "c1.1", "--timeout", "1s"]);
    assert_eq!(ran.code, 3, "{ran:?}");
    let hint = untimed(&ran.stdout, "was last seen at ");
    let hint = untimed(&hint, "Not found in herdr at ");
    assert_eq!(
        hint.lines().nth(1),
        Some("c1.1: reviewer was last seen at TIME. Not found in herdr at TIME.")
    );
    // It was asked again and again.
    assert!(herdr.requests() > before + 3);
}

#[test]
fn a_recipient_that_herdr_shows_is_waited_for_with_its_state_as_a_hint() {
    let world = World::with_limits(quick());
    let (herdr, planner, _) = asked(&world);
    for state in ["idle", "blocked", "done", "unknown"] {
        herdr.list([claude(SESSION, "w1:p1", state)]);
        let ran = planner.run(&["wait", "c1.1", "--timeout", "1s"]);
        assert_eq!((ran.code, ran.stderr.as_str()), (3, ""), "{ran:?}");
        let hint = untimed(&ran.stdout, "was last seen at ");
        let hint = untimed(&hint, &format!("herdr said {state} at "));
        assert_eq!(
            hint.lines().nth(1),
            Some(&*format!(
                "c1.1: reviewer was last seen at TIME. herdr said {state} at TIME."
            ))
        );
    }
}

#[test]
fn a_state_that_herdr_did_not_give_is_not_given_for_it() {
    let world = World::with_limits(quick());
    let (herdr, planner, _) = asked(&world);
    let shown = |pane, state| claude(SESSION, pane, state);
    for (listed, hint) in [
        (
            vec![shown("w1:p1", "idle"), shown("w2:p2", "working")],
            "herdr showed it in several panes at TIME.",
        ),
        (
            vec![shown("w1:p1", "resting")],
            "herdr said something that broker does not know at TIME.",
        ),
    ] {
        herdr.list(listed);
        let ran = planner.run(&["wait", "c1.1", "--timeout", "1s"]);
        assert_eq!((ran.code, ran.stderr.as_str()), (3, ""), "{ran:?}");
        let (seen, said) = hint.split_once("TIME").unwrap();
        assert!(ran.stdout.contains(seen), "{ran:?}");
        assert_eq!(
            untimed(&untimed(&ran.stdout, "was last seen at "), seen)
                .lines()
                .nth(1),
            Some(&*format!(
                "c1.1: reviewer was last seen at TIME. {seen}TIME{said}"
            ))
        );
    }
}

#[test]
fn a_reply_that_comes_as_it_is_found_wins() {
    let world = World::with_limits(quick());
    let (herdr, planner, reviewer) = asked(&world);
    herdr.list([]);
    // The daemon has its second absence only after the Reply is stored.
    let first = AtomicBool::new(true);
    let replied = AtomicBool::new(false);
    herdr.before_answering(move |_| {
        if !first.swap(false, Ordering::SeqCst) && !replied.swap(true, Ordering::SeqCst) {
            reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
        }
    });
    assert_eq!(
        planner.run(&["wait", "c1.1"]).ok(),
        "reply: c1.2 from reviewer answers c1.1 (ok)\nnext: forge-broker read c1\n"
    );
}

#[test]
fn mail_wins_over_it_and_a_late_reply_settles_the_call() {
    let world = World::with_limits(Limits {
        absence: Duration::ZERO,
        ..quick()
    });
    let (herdr, planner, reviewer) = asked(&world);
    reviewer.send("c1", "Which branch?");
    herdr.list([]);
    world.assert_state("reviewer", "unknown, not found in herdr");
    world.assert_state("reviewer", "Ended");
    assert_eq!(
        planner.run(&["wait", "c1.1"]).ok(),
        "mail: c1.2 from reviewer\nnext: forge-broker read c1\n"
    );
    planner.run(&["read", "c1"]).ok();
    assert_ended(&planner.run(&["wait", "c1.1"]));
    reviewer.run_input(&["reply", "c1.1"], "Late.").ok();
    planner.run(&["read", "c1"]).ok();
    for state in ["unknown, not found in herdr", "Ended"] {
        world.assert_state("reviewer", state);
    }
    assert_eq!(
        planner.run(&["wait", "c1.1"]).ok(),
        "settled: c1.1 was answered by c1.3 (ok), already read\n"
    );
}

#[test]
fn a_session_seen_again_is_waited_for_again() {
    let world = World::with_limits(quick());
    let (herdr, planner, reviewer) = asked(&world);
    herdr.list([]);
    assert_ended(&planner.run(&["wait", "c1.1"]));
    // herdr is asked before what is known is reported.
    herdr.list([claude(SESSION, "w2:p2", "idle")]);
    let wait = planner.start(&["wait", "c1.1"]);
    world.until_waiting("planner", true);
    reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    assert!(wait.end().ok().starts_with("reply: c1.2 "));
}

#[test]
fn an_agent_that_is_continued_is_waited_for_on_its_new_session() {
    let world = World::with_limits(quick());
    let (herdr, planner, _) = asked(&world);
    herdr.list([]);
    assert_ended(&planner.run(&["wait", "c1.1"]));
    let next = world.claude("next");
    next.run(&["register", "--continue", "reviewer"]).ok();
    let ran = planner.run(&["wait", "c1.1", "--timeout", "1s"]);
    assert_eq!(ran.code, 3, "{ran:?}");
}

#[test]
fn only_request_targets_have_herdr_asked() {
    let world = World::with_limits(quick());
    let (herdr, planner, reviewer) = asked(&world);
    reviewer.request("planner", "Plan it.");
    planner.run(&["read", "c2"]).ok();
    herdr.list([]);
    let before = herdr.requests();
    for args in [
        &["wait", "c1", "c2", "--timeout", "1s"][..],
        &["wait", "--timeout", "1s"][..],
    ] {
        let ran = planner.run(args);
        assert_eq!(ran.code, 3, "{ran:?}");
        assert!(!ran.stdout.contains("ended-without-reply"), "{ran:?}");
    }
    assert_eq!(herdr.requests(), before);
    // With no target, what is known is listed on timeout, and only then.
    assert_ended(&planner.run(&["wait", "c1.1"]));
    let before = herdr.requests();
    let ran = planner.run(&["wait", "--timeout", "1s"]);
    assert_eq!(ran.code, 3, "{ran:?}");
    assert_eq!(
        untimed(&ran.stdout, "last seen ").lines().nth(1),
        Some(
            "ended-without-reply: reviewer Ended before answering c1.1 (last seen TIME). A late Reply is still possible."
        )
    );
    assert_eq!(planner.run(&["wait", "c1", "--timeout", "1s"]).code, 3);
    assert_eq!(herdr.requests(), before);
}

#[test]
fn it_is_asked_once_in_a_wait_shorter_than_its_interval() {
    let world = World::new();
    let (herdr, planner, _) = asked(&world);
    let before = herdr.requests();
    let wait = planner.start(&["wait", "c1.1", "--timeout", "1s"]);
    // Whatever else happens meanwhile.
    for _ in 0..10 {
        planner.run(&["inbox"]).ok();
    }
    assert_eq!(wait.end().code, 3);
    // Each `inbox` asked once too.
    assert_eq!(herdr.requests(), before + 11);
}

#[test]
fn a_slow_herdr_holds_up_neither_mail_nor_another_problem() {
    let world = World::with_limits(Limits {
        lookup: Duration::from_secs(8),
        ..quick()
    });
    let (herdr, planner, reviewer) = asked(&world);
    let fixer = world.agent("fixer");
    planner.request("fixer", "Fix it.");
    planner.request("reviewer", "Again.");
    herdr.answer(|_| None);
    let before = herdr.requests();
    let wait = planner.start(&["wait", "c2.1", "c1.1"]);
    while herdr.requests() == before {
        thread::sleep(Duration::from_millis(1));
    }
    let started = Instant::now();
    reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    assert!(wait.end().ok().starts_with("reply: c1.2 "));
    assert!(started.elapsed() < Duration::from_secs(5));
    planner.run(&["read", "c1"]).ok();
    fixer.run(&["read", "c2"]).ok();
    world
        .claude("new")
        .run(&["register", "--replace", "fixer"])
        .ok();
    let started = Instant::now();
    let ran = planner.run(&["wait", "c3.1", "c2.1"]);
    assert!(started.elapsed() < Duration::from_secs(5));
    assert_eq!(ran.code, 4, "{ran:?}");
    assert!(ran.stdout.starts_with("recipient retired: "), "{ran:?}");
}

#[test]
fn a_restarted_daemon_goes_on_from_what_was_observed() {
    // The first daemon never finds that it Ended, and the second looks for it once in this wait.
    let limits = |absence| Limits {
        absence,
        check: Duration::from_secs(600),
        ..Limits::default()
    };
    let mut world = World::with_limits(limits(Duration::from_secs(600)));
    let (herdr, planner, _) = asked(&world);
    let wait = planner.start(&["wait", "c1.1", "--timeout", "20s"]);
    world.until_waiting("planner", true);
    herdr.list([]);
    world.assert_state("reviewer", "unknown, not found in herdr");
    world.stop();
    let before = herdr.requests();
    world.start(limits(Duration::ZERO));
    assert_ended(&wait.end());
    assert_eq!(herdr.requests(), before + 1);
}
