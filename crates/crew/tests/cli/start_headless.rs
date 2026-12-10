//! `start --terminal headless` on the host: the daemon reserves the Start and signs its token, the
//! CLI launches the Kind detached through crew's launcher, and reports what became of it.
use crate::support::World;
use forge_identity::{PublicKey, check};
use serde_json::Value;
use std::{fs, time::SystemTime};

const HEADLESS: [&str; 6] = [
    "start",
    "claude",
    "--label",
    "reviewer",
    "--terminal",
    "headless",
];

fn start<'a>(extra: &[&'a str]) -> Vec<&'a str> {
    [&HEADLESS[..], extra].concat()
}

/// crew's public key, as `identity key` shows it.
fn public_key(world: &World) -> PublicKey {
    let shown = world.person().run(&["identity", "key"]).ok();
    shown.lines().next().unwrap().parse().unwrap()
}

#[test]
fn a_headless_start_runs_the_kind_with_the_prompt_and_its_identity() {
    let world = World::new();
    let prompt = "Review the diff.\n\nThen say:\n  done \"now\"\n";
    let ran = world.person().run_input(
        &start(&["--prompt-file", "-", "--", "--model", "sonnet"]),
        prompt,
    );
    let shown = ran.ok();
    let record = world.record("s1");
    assert!(shown.starts_with("s1 started"), "{shown}");
    assert!(
        shown.contains(&format!("process group {}", record.pid)),
        "{shown}"
    );

    assert_eq!(record.kind, "claude");
    assert_eq!(record.args, ["--model", "sonnet", "-p", prompt]);
    assert_eq!(record.cwd, world.work());
    assert_eq!(record.env["FORGE_CREW_LABEL"], "reviewer");
    assert_eq!(record.env["FORGE_CREW_START"], "s1");
    // The Caller's own environment comes along.
    assert_eq!(record.env["TZ"], "UTC");

    let token = &record.env["FORGE_IDENTITY"];
    let checked = check(token, &[public_key(&world)], SystemTime::now()).unwrap();
    assert_eq!(checked.start.as_deref(), Some("s1"));
    assert_eq!(checked.expires, None);
    let shown: Value = world.person().json(&["show", "s1"]);
    assert_eq!(shown["start"]["principal"], checked.principal.to_string());
    assert_eq!(shown["start"]["state"], "started");
    assert!(!record.args.iter().any(|arg| arg.contains(token.as_str())));
}

#[test]
fn pi_runs_its_one_shot_mode_too() {
    let world = World::new();
    let ran = world.person().run(&[
        "start",
        "pi",
        "--label",
        "linter",
        "--terminal",
        "headless",
        "--prompt",
        "Lint it.",
    ]);
    ran.ok();
    let record = world.record("s1");
    assert_eq!(record.kind, "pi");
    assert_eq!(record.args, ["-p", "Lint it."]);
}

#[test]
fn the_launch_file_is_gone_and_the_directory_keeps_no_token_or_prompt() {
    let world = World::new();
    let prompt = "a prompt nobody keeps";
    world.person().run(&start(&["--prompt", prompt])).ok();
    let record = world.record("s1");
    let token = &record.env["FORGE_IDENTITY"];
    let secret = fs::read_to_string(world.daemon_directory().join("identity.key")).unwrap();
    let secret = secret.trim_end();

    let mut pending = vec![world.daemon_directory()];
    let mut files = Vec::new();
    while let Some(directory) = pending.pop() {
        for entry in fs::read_dir(&directory).unwrap() {
            let path = entry.unwrap().path();
            if path.is_symlink() {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else if path.is_file() {
                files.push(path);
            }
        }
    }
    let launches = world.daemon_directory().join("launches");
    assert!(launches.is_dir());
    assert_eq!(fs::read_dir(&launches).unwrap().count(), 0);
    for file in files {
        let bytes = fs::read(&file).unwrap();
        let holds = |text: &str| bytes.windows(text.len()).any(|w| w == text.as_bytes());
        assert!(!holds(token), "{} holds the token", file.display());
        assert!(!holds(prompt), "{} holds the prompt", file.display());
        if !file.ends_with("identity.key") {
            assert!(!holds(secret), "{} holds the key", file.display());
        }
    }
}
