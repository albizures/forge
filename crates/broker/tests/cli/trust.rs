//! The Issuers broker trusts, which the Operator adds, lists and removes.
use crate::support::{Caller, World};
use forge_broker::Limits;
use forge_identity::SecretKey;

/// A new Issuer's public key, as `k4.public`, and its key id, as `k4.pid`.
fn issuer() -> (String, String) {
    let public = SecretKey::generate().unwrap().public_key();
    (public.to_string(), public.key_id().to_string())
}

/// The rows of `trust list`, as their cells, without the time each Issuer was added.
#[track_caller]
fn listed(operator: &Caller) -> Vec<Vec<String>> {
    let listed = operator.run(&["trust", "list", "--operator"]).ok();
    if listed == "no Issuers are trusted\n" {
        return Vec::new();
    }
    let mut lines = listed.lines();
    let head: Vec<&str> = lines.next().unwrap().split_whitespace().collect();
    assert_eq!(head, ["KEY", "ID", "NICKNAME", "ADDED"], "{listed}");
    lines
        .map(|line| {
            let cells: Vec<&str> = line.split_whitespace().collect();
            assert!(cells.len() >= 3, "{listed}");
            assert!(cells[2].contains(':'), "no time in {line}");
            cells[..2].iter().map(|&cell| cell.to_owned()).collect()
        })
        .collect()
}

#[test]
fn the_operator_adds_lists_and_removes_issuers_without_a_restart() {
    let world = World::new();
    let operator = world.person();
    let ((crew, crew_id), (other, other_id)) = (issuer(), issuer());
    assert_eq!(
        operator.run(&["trust", "list", "--operator"]).ok(),
        "no Issuers are trusted\n"
    );

    assert_eq!(
        operator
            .run(&["trust", "add", &crew, "--nickname", "crew", "--operator"])
            .ok(),
        format!("trusted Issuer {crew_id} (crew)\n")
    );
    assert_eq!(
        operator.run(&["trust", "add", &other, "--operator"]).ok(),
        format!("trusted Issuer {other_id}\n")
    );
    assert_eq!(
        listed(&operator),
        [
            [crew_id.clone(), "crew".into()],
            [other_id.clone(), "-".into()]
        ]
    );

    assert_eq!(
        operator
            .run(&["trust", "remove", "crew", "--operator"])
            .ok(),
        format!("no longer trusts Issuer {crew_id} (crew)\n")
    );
    assert_eq!(listed(&operator), [[other_id.clone(), "-".to_owned()]]);
    assert_eq!(
        operator
            .run(&["trust", "remove", &other, "--operator"])
            .ok(),
        format!("no longer trusts Issuer {other_id}\n")
    );
    assert_eq!(
        operator.run(&["trust", "list", "--operator"]).ok(),
        "no Issuers are trusted\n"
    );
}

#[test]
fn an_issuer_can_be_removed_by_the_key_id_that_the_list_shows() {
    let world = World::new();
    let operator = world.person();
    let (key, id) = issuer();
    operator.run(&["trust", "add", &key, "--operator"]).ok();
    operator.run(&["trust", "remove", &id, "--operator"]).ok();
    assert_eq!(listed(&operator), Vec::<Vec<String>>::new());
}

#[test]
fn trusted_issuers_are_kept_across_a_restart() {
    let mut world = World::new();
    let (key, id) = issuer();
    world
        .person()
        .run(&["trust", "add", &key, "--nickname", "crew", "--operator"])
        .ok();
    world.stop();
    world.start(Limits::default());
    assert_eq!(listed(&world.person()), [[id, "crew".to_owned()]]);
}

#[test]
fn a_malformed_key_is_refused_and_a_secret_one_is_not_repeated() {
    let world = World::new();
    let operator = world.person();
    let secret = SecretKey::generate().unwrap().to_paserk();
    let (public, _) = issuer();
    let truncated = &public[..public.len() - 2];
    for key in ["crew", truncated, &secret] {
        let refused = operator.run(&["trust", "add", key, "--operator"]).failed(1);
        assert_eq!(
            refused, "refused: an Issuer's key is a PASERK k4.public.\n",
            "{key}"
        );
    }
    assert_eq!(listed(&operator), Vec::<Vec<String>>::new());
}

#[test]
fn a_key_or_nickname_that_is_already_trusted_is_refused() {
    let world = World::new();
    let operator = world.person();
    let ((crew, crew_id), (other, _)) = (issuer(), issuer());
    operator
        .run(&["trust", "add", &crew, "--nickname", "crew", "--operator"])
        .ok();

    assert_eq!(
        operator
            .run(&["trust", "add", &crew, "--nickname", "again", "--operator"])
            .failed(1),
        format!("refused: Issuer {crew_id} is already trusted, as crew.\n")
    );
    assert_eq!(
        operator
            .run(&["trust", "add", &other, "--nickname", "crew", "--operator"])
            .failed(1),
        format!("refused: the nickname crew is taken by Issuer {crew_id}.\n")
    );
    assert_eq!(
        operator
            .run(&["trust", "add", &other, "--nickname", "Crew!", "--operator"])
            .failed(1),
        "refused: a nickname is 1 to 40 lowercase letters, digits and hyphens, starting with a letter.\n"
    );
    assert_eq!(listed(&operator), [[crew_id, "crew".to_owned()]]);
}

#[test]
fn removing_an_issuer_that_is_not_trusted_is_refused() {
    let world = World::new();
    let operator = world.person();
    let ((crew, crew_id), (other, other_id)) = (issuer(), issuer());
    operator
        .run(&["trust", "add", &crew, "--nickname", "crew", "--operator"])
        .ok();
    for unknown in ["planner", &other, &other_id, "k4.public.nonsense"] {
        assert_eq!(
            operator
                .run(&["trust", "remove", unknown, "--operator"])
                .failed(1),
            format!("refused: no trusted Issuer has the key or nickname {unknown}.\n")
        );
    }
    assert_eq!(listed(&operator), [[crew_id, "crew".to_owned()]]);
}

#[test]
fn every_trust_command_is_the_operators_and_refused_to_a_participant() {
    let world = World::new();
    let (key, _) = issuer();
    let commands: [&[&str]; 3] = [
        &["trust", "add", &key],
        &["trust", "list"],
        &["trust", "remove", &key],
    ];
    for command in commands {
        assert_eq!(
            world.person().run(command).failed(1),
            "refused: trust is the Operator's, and needs --operator.\n",
            "{command:?}"
        );
        let mut as_operator = command.to_vec();
        as_operator.push("--operator");
        for participant in [
            world.claude("s1"),
            world.person().env("AI_AGENT", "anything"),
        ] {
            assert_eq!(
                participant.run(&as_operator).failed(1),
                "refused: --operator is for people, and AI_AGENT is set.\n",
                "{command:?}"
            );
        }
    }
    assert_eq!(listed(&world.person()), Vec::<Vec<String>>::new());
}
