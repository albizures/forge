//! Answers that do not arrive.
use crate::support::{Proxy, World, short};
use broker::{Build, Limits};

#[test]
fn a_retry_finds_what_the_first_attempt_did() {
    let world = World::new();
    let socket = world.root().join("proxy.sock");
    let proxy = Proxy::start(&socket, &world.socket(), 1);
    let agent = world.claude("s1").env("BROKER_SOCKET", &socket);
    let output = agent.run(&["register", "--name", "planner"]).ok();
    assert!(output.starts_with("registered as planner"), "{output}");
    assert_eq!(proxy.requests(), 2);
}

#[test]
fn a_change_whose_answer_is_lost_is_unknown_and_never_failed() {
    let world = World::new();
    let socket = world.root().join("proxy.sock");
    let _proxy = Proxy::start(&socket, &world.socket(), usize::MAX);
    let agent = world.claude("s1").env("BROKER_SOCKET", &socket);
    assert_eq!(
        agent
            .run_with(short(), &["register", "--name", "planner"])
            .failed(7),
        "unknown: the answer to this register was lost; it may have been done.\n\
         next: run the same command again; if this one was done, it only prints your Name.\n"
    );
    world.person().run(&["agents", "planner"]).ok();
}

#[test]
fn a_retry_that_meets_another_protocol_leaves_the_result_unknown() {
    let world = World::new();
    let mut upgraded = World::without_daemon();
    upgraded.start_build(
        Limits::default(),
        Build {
            protocol: 2,
            ..Build::current()
        },
    );
    let socket = world.root().join("proxy.sock");
    let daemons = [world.socket(), upgraded.socket()];
    let _proxy = Proxy::route(&socket, 1, move |before| daemons[before.min(1)].clone());
    let failed = world
        .claude("s1")
        .env("BROKER_SOCKET", &socket)
        .run(&["register", "--name", "planner"])
        .failed(7);
    assert!(failed.starts_with("unknown: "), "{failed}");
    world.person().run(&["agents", "planner"]).ok();
}

#[test]
fn a_listing_whose_answer_is_lost_is_only_unavailable() {
    let world = World::new();
    let socket = world.root().join("proxy.sock");
    let _proxy = Proxy::start(&socket, &world.socket(), usize::MAX);
    let failed = world
        .person()
        .env("BROKER_SOCKET", &socket)
        .run_with(short(), &["agents"])
        .failed(6);
    assert!(failed.starts_with("broker unavailable: "), "{failed}");
}
