//! Crew's signing key: made on the daemon's first start, shown with `identity key`, replaced with
//! `identity rotate --operator`.
use crate::support::{World, arg};
use forge_crew::{Build, Daemon, DaemonConfig, Limits, Word};
use forge_identity::{KeyId, PublicKey};
use serde_json::Value;
use std::{fs, os::unix::fs::PermissionsExt, path::Path};

/// What `identity key` prints: the public key and its key id, each on its own line, each checked
/// by parsing it as PASERK.
fn shown_key(world: &World) -> (String, String) {
    let shown = world.person().run(&["identity", "key"]).ok();
    let lines: Vec<&str> = shown.lines().collect();
    assert_eq!(lines.len(), 2, "{shown}");
    let public: PublicKey = lines[0].parse().expect("a k4.public key");
    let id: KeyId = lines[1].parse().expect("a k4.pid key id");
    assert_eq!(public.key_id(), id);
    (lines[0].to_owned(), lines[1].to_owned())
}

fn key_file(world: &World) -> std::path::PathBuf {
    world.daemon_directory().join("identity.key")
}

fn start(directory: &Path) -> Result<Daemon, forge_crew::Failure> {
    Daemon::start(DaemonConfig {
        directory: directory.to_owned(),
        limits: Limits::default(),
        build: Build::current(),
    })
}

#[test]
fn the_first_start_makes_an_owner_only_key_that_later_starts_keep() {
    let mut world = World::new();
    let (public, id) = shown_key(&world);
    assert!(public.starts_with("k4.public."), "{public}");
    assert!(id.starts_with("k4.pid."), "{id}");
    let file = key_file(&world);
    let mode = fs::metadata(&file).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600, "{mode:o}");
    let secret = fs::read_to_string(&file).unwrap();
    assert!(
        secret.starts_with("k4.secret."),
        "the key file holds a PASERK k4.secret"
    );

    world.stop();
    world.start(Limits::default());
    assert_eq!(shown_key(&world), (public.clone(), id.clone()));
    assert_eq!(fs::read_to_string(&file).unwrap(), secret);

    let json = world.person().json(&["identity", "key"]);
    assert_eq!(
        json,
        serde_json::json!({"public_key": public, "key_id": id})
    );
}

#[test]
fn a_key_that_is_not_a_secret_key_refuses_start_and_is_left_as_it_is() {
    let public = forge_identity::SecretKey::generate()
        .unwrap()
        .public_key()
        .to_string();
    for text in [
        "nonsense\n".to_owned(),
        String::new(),
        format!("{public}\n"),
    ] {
        let world = World::without_daemon();
        let directory = world.daemon_directory();
        fs::create_dir(&directory).unwrap();
        fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
        fs::write(key_file(&world), &text).unwrap();

        let failure = start(&directory)
            .err()
            .expect("the daemon refuses to start");
        assert_eq!(failure.word, Word::KeyUnusable, "{failure}");
        assert_eq!(failure.word.exit_code(), 1);
        assert!(
            failure
                .message
                .starts_with("identity.key is not a PASERK k4.secret key."),
            "{failure}"
        );
        assert!(!failure.message.contains("k4.public."), "{failure}");
        assert_eq!(fs::read_to_string(key_file(&world)).unwrap(), text);
        assert!(!world.socket().exists());
    }
}

#[test]
fn an_unreadable_key_refuses_start_as_an_ordinary_failure() {
    let world = World::without_daemon();
    let directory = world.daemon_directory();
    fs::create_dir(&directory).unwrap();
    fs::set_permissions(&directory, fs::Permissions::from_mode(0o700)).unwrap();
    // A directory cannot be read as a file, even by root.
    fs::create_dir(key_file(&world)).unwrap();

    let ran = world
        .person()
        .run(&["daemon", "run", "--dir", arg(&directory)]);
    assert_eq!(ran.code, 1, "{ran:?}");
    assert!(
        ran.stderr
            .contains("forge-crew: key-unusable: identity.key cannot be read ("),
        "{ran:?}"
    );
    assert!(key_file(&world).is_dir());
    assert!(!world.socket().exists());
}

#[test]
fn rotate_needs_the_operator_flag() {
    let world = World::new();
    let before = shown_key(&world);
    let message = world
        .person()
        .run(&["identity", "rotate"])
        .refused(1, "operator-only");
    assert!(message.contains("--operator"), "{message}");
    world
        .person()
        .run(&["identity", "rotate", "--json"])
        .refused_json(1, "operator-only");
    assert_eq!(shown_key(&world), before);
}

#[test]
fn rotate_is_refused_to_an_agent() {
    let world = World::new();
    let before = shown_key(&world);
    for value in ["1", "claude", ""] {
        let message = world
            .person()
            .env("AI_AGENT", value)
            .run(&["identity", "rotate", "--operator"])
            .refused(1, "operator-only");
        assert!(message.contains("AI_AGENT"), "{message}");
    }
    assert_eq!(shown_key(&world), before);
}

#[test]
fn rotate_replaces_the_key_and_prints_both_keys_and_the_steps() {
    let mut world = World::new();
    let (old, old_id) = shown_key(&world);
    let shown = world
        .person()
        .run(&["identity", "rotate", "--operator"])
        .ok();
    let (new, new_id) = shown_key(&world);
    assert_ne!(new, old);
    assert_eq!(
        shown,
        format!(
            "replaced crew's signing key. Tokens the old key signed pass wherever it is still trusted.\n\
             old key  {old}\n\
             old id   {old_id}\n\
             new key  {new}\n\
             new id   {new_id}\n\
             For every Tool that trusts this Issuer, trust the new key, then stop trusting the old one:\n  \
             forge-<tool> trust add {new}\n  \
             forge-<tool> trust remove {old}\n"
        )
    );

    // It lasts.
    world.stop();
    world.start(Limits::default());
    assert_eq!(shown_key(&world), (new.clone(), new_id.clone()));

    let json: Value = world.person().json(&["identity", "rotate", "--operator"]);
    let (newest, newest_id) = shown_key(&world);
    assert_eq!(
        json,
        serde_json::json!({
            "old": {"public_key": new, "key_id": new_id},
            "new": {"public_key": newest, "key_id": newest_id},
        })
    );
}
