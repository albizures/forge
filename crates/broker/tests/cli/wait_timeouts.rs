//! How long a `wait` waits, and what it says when nothing came.
use crate::support::World;
use std::time::{Duration, Instant};

#[test]
fn a_timeout_settles_nothing_and_can_be_waited_out_again() {
    let world = World::new();
    let planner = world.participant("planner");
    let reviewer = world.participant("reviewer");
    planner.request("reviewer", "Review it.");
    let pi = world.pi("p1");
    pi.run(&["register", "--name", "fixer"]).ok();
    let before = planner.run(&["inbox"]).ok();
    for (args, caller, next) in [
        (
            &["wait", "c1.1", "c1", "--timeout", "1s"][..],
            &planner,
            "c1.1: reviewer was last seen at TIME.\n\
             next: tell your user, or wait again: forge-broker wait c1.1 c1 --timeout 12h (run in the background)\n",
        ),
        (
            &["wait", "--timeout", "1s"],
            &planner,
            "next: tell your user, or wait again: forge-broker wait --timeout 12h (run in the background)\n",
        ),
        (
            &["wait", "--timeout", "1s"],
            &pi,
            "next: tell your user, or wait again: forge-broker wait --timeout 12h (in the foreground)\n",
        ),
    ] {
        let started = Instant::now();
        let ran = caller.run(args);
        assert!(started.elapsed() >= Duration::from_secs(1));
        assert_eq!((ran.code, ran.stderr.as_str()), (3, ""), "{ran:?}");
        assert_eq!(
            untimed(&ran.stdout),
            format!(
                "timeout: nothing after 1s. Nothing is settled; it is safe to wait again.\n{next}"
            ),
        );
    }
    assert_eq!(planner.run(&["inbox"]).ok(), before);
    reviewer.run(&["read", "c1"]).ok();
    reviewer.run_input(&["reply", "c1.1"], "Done.").ok();
    planner.run(&["wait", "c1.1", "--timeout", "1s"]).ok();
}

/// Replaces the `14:02` in `at 14:02.`
fn untimed(output: &str) -> String {
    match output.split_once(" at ") {
        Some((before, after)) => {
            let (time, after) = after.split_once('.').unwrap();
            assert!(time.len() >= 5 && time.contains(':'), "{output}");
            format!("{before} at TIME.{after}")
        }
        None => output.to_owned(),
    }
}

#[test]
fn the_timeout_is_1_second_to_24_hours_and_100_seconds_by_default() {
    let world = World::new();
    let planner = world.participant("planner");
    let help = planner.run(&["wait", "--help"]).ok();
    assert!(help.contains("[default: 100s]"), "{help}");
    world.participant("other").send("planner", "Hello.");
    for accepted in ["1s", "100s", "86400s", "30m", "1440m", "24h"] {
        planner.run(&["wait", "--timeout", accepted]).ok();
    }
    for refused in [
        "0s",
        "86401s",
        "1441m",
        "25h",
        "100",
        "s",
        "",
        "-1s",
        "1.5h",
        "+1s",
        "1d",
        "1 s",
        "99999999999999999999s",
        "18446744073709551615h",
    ] {
        let failed = planner
            .run(&["wait", &format!("--timeout={refused}")])
            .failed(2);
        assert!(failed.starts_with("usage: "), "{refused}: {failed}");
    }
}
