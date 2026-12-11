//! A token holder registering: its Principal is bound to a Name for good.
use crate::support::{TestIssuer, World, post, principal};

#[test]
fn a_token_holder_registers_under_the_name_it_asks_for() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    let someone = principal();
    let holder = world.token_holder(&issuer.token(&someone));
    assert_eq!(
        holder.run(&["register", "--name", "child"]).ok(),
        "registered as child\nnext: forge-broker inbox\n"
    );
    // Its one Session is of the vendor kind token, with its Principal for an ID.
    let listed = world.person().run(&["participants", "child"]).ok();
    let session = listed.lines().last().unwrap();
    let cells: Vec<&str> = session.split_whitespace().collect();
    assert_eq!(cells[..2], [someone.as_str(), "token"], "{listed}");
    // Its one Session goes on: the same register is told it is registered already.
    assert_eq!(
        holder.run(&["register", "--name", "child"]).ok(),
        "registered as child (already)\n"
    );
}

#[test]
fn a_name_that_is_held_is_refused_with_a_hint_to_register_without_one() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    world.participant("child");
    let holder = world.token_holder(&issuer.token(&principal()));
    assert_eq!(
        holder.run(&["register", "--name", "child"]).failed(1),
        "refused: child is taken by another Participant. Register without --name to be given a Name.\n\
         next: forge-broker register\n"
    );
    let registered = holder.run(&["register"]).ok();
    let name = registered
        .strip_prefix("registered as agent-")
        .and_then(|rest| rest.strip_suffix("\nnext: forge-broker inbox\n"))
        .unwrap_or_else(|| panic!("{registered}"));
    assert_eq!(name.len(), 4, "{registered}");
}

#[test]
fn a_token_holder_can_neither_continue_nor_replace() {
    let issuer = TestIssuer::new();
    let world = World::restricted(&issuer);
    world.participant("host");
    let holder = world.token_holder(&issuer.token(&principal()));
    for flag in ["--continue", "--replace"] {
        let refused = holder.run(&["register", flag, "host"]).failed(1);
        assert_eq!(
            refused,
            "refused: a token holder is only ever the Participant its token is bound to, so --continue and --replace are not for it.\n\
             next: forge-broker register\n"
        );
    }
    // host is untouched.
    let listed = world.person().run(&["participants"]).ok();
    assert!(
        listed.lines().any(|line| line.starts_with("host ")),
        "{listed}"
    );
}

#[test]
fn a_token_is_optional_on_the_main_socket_and_registers_the_same_way() {
    let issuer = TestIssuer::new();
    let world = World::new();
    world.trust(&issuer);
    let holder = world
        .person()
        .env("FORGE_IDENTITY", issuer.token(&principal()));
    assert_eq!(
        holder.run(&["register", "--name", "child"]).ok(),
        "registered as child\nnext: forge-broker inbox\n"
    );
    // A token from an Issuer that is not trusted is refused there too.
    let stranger = TestIssuer::new();
    let refused = world
        .person()
        .env("FORGE_IDENTITY", stranger.token(&principal()))
        .run(&["register"])
        .failed(5);
    assert!(refused.starts_with("token refused: "), "{refused}");
}

#[test]
fn no_request_body_can_name_a_token_holders_session() {
    let world = World::new();
    let someone = principal();
    let body = serde_json::json!({
        "id": "6a0e4b8e-3c1f-4d2a-9b7e-0f1e2d3c4b5a",
        "session": {"vendor": "token", "id": someone},
        "directory": "/",
        "wanted": {"New": "child"},
    })
    .to_string();
    let request = format!(
        "POST /register HTTP/1.1\r\nhost: broker\r\ncontent-type: application/json\r\n\
         x-broker-protocol: {}\r\nconnection: close\r\ncontent-length: {}\r\n\r\n{body}",
        forge_broker::Build::current().protocol,
        body.len()
    );
    let answer = post(&world.socket(), &request);
    assert!(answer.starts_with("HTTP/1.1 422 "), "{answer}");
    assert!(answer.contains("vendor"), "{answer}");
    assert_eq!(
        world.person().run(&["participants"]).ok(),
        "no Participants are registered\n"
    );
}
