//! The Claude Code plugin's hooks, run as Claude Code runs them: the commands of the plugin's own
//! `hooks.json`, in a shell, with the hook input on stdin. Each behavior is tried in every shell
//! found here, with nothing on the `PATH` but that shell, as `sh`, and `forge-broker`.
use crate::support::{Caller, Proxy, Ran, World};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    os::unix::{fs::symlink, process::CommandExt},
    path::{Path, PathBuf},
    process::{Child, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

const PLUGIN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/adapters/claude");
const STAND_IN: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cli/support/stand-in.sh");

/// An interactive Claude Code session, `session-of-planner`, with the plugin installed.
struct Session {
    /// The environment of its hooks.
    caller: Caller,
    plugin: PathBuf,
    bin: PathBuf,
    /// What the stand-in for `forge-broker` is told and notes.
    stand_in: PathBuf,
}

/// The shells to try: what `sh` is here, and stricter or other ones where they are installed.
fn shells() -> Vec<&'static Path> {
    let shells: Vec<&Path> = ["/bin/sh", "/bin/dash", "/bin/bash"]
        .map(Path::new)
        .into_iter()
        .filter(|shell| shell.exists())
        .collect();
    assert!(!shells.is_empty());
    shells
}

fn copy(from: &Path, to: &Path) {
    fs::create_dir(to).unwrap();
    for entry in fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let to = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy(&entry.path(), &to);
        } else {
            fs::copy(entry.path(), to).unwrap();
        }
    }
}

impl Session {
    /// Installs the plugin as Claude Code does, as a copy of its folder alone.
    fn new(world: &World, shell: &Path) -> Self {
        let plugin = world.root().join("an installed plugin");
        copy(Path::new(PLUGIN), &plugin);
        symlink(shell, world.bin().join("sh")).unwrap();
        let stand_in = world.root().join("stand-in");
        fs::create_dir(&stand_in).unwrap();
        let session = Self {
            caller: world
                .person()
                .env("AI_AGENT", "claude-code_2-1-352_harness")
                .env("CLAUDE_CODE_SESSION_ID", "session-of-planner")
                .env("CLAUDE_CODE_SESSION_ATTENDED", "1")
                .env("CLAUDE_PLUGIN_ROOT", &plugin)
                .env("STAND_IN", &stand_in),
            plugin,
            bin: world.bin(),
            stand_in,
        };
        session.put_broker(|broker| {
            symlink(env!("CARGO_BIN_EXE_forge-broker"), broker).unwrap();
        });
        session
    }

    /// Puts another `forge-broker` on the `PATH`.
    fn put_broker(&self, put: impl FnOnce(&Path)) {
        let broker = self.bin.join("forge-broker");
        // Fails only while there is none.
        let _ = fs::remove_file(&broker);
        put(&broker);
    }

    /// Every hook of the plugin, with its event.
    fn hooks(&self) -> Vec<(String, Value)> {
        let file = fs::read_to_string(self.plugin.join("hooks/hooks.json")).unwrap();
        let file: Value = serde_json::from_str(&file).unwrap();
        let mut hooks = Vec::new();
        for (event, groups) in file["hooks"].as_object().unwrap() {
            for group in groups.as_array().unwrap() {
                assert_eq!(group.get("matcher"), None, "{event} is for every reason");
                for hook in group["hooks"].as_array().unwrap() {
                    hooks.push((event.clone(), hook.clone()));
                }
            }
        }
        hooks
    }

    /// The only hook of this event.
    #[track_caller]
    fn hook(&self, event: &str) -> Value {
        let mut hooks = self.hooks();
        hooks.retain(|(of, _)| of == event);
        assert_eq!(hooks.len(), 1, "{event}: {hooks:?}");
        hooks.remove(0).1
    }

    /// Starts the hook of this event, with these further fields in its input.
    #[track_caller]
    fn fire(&self, event: &str, more: &Value) -> Child {
        let hook = self.hook(event);
        assert_eq!(hook["type"], "command");
        let mut input = json!({
            "session_id": "session-of-planner",
            "transcript_path": "/home/me/.claude/projects/app/session-of-planner.jsonl",
            "cwd": "/home/me/app",
            "hook_event_name": event,
        });
        let fields = input.as_object_mut().unwrap();
        fields.extend(more.as_object().unwrap().clone());
        let mut child = self
            .shell(hook["command"].as_str().unwrap())
            .process_group(0)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        // A hook that takes nothing from its input may not read it.
        let _ = writeln!(child.stdin.take().unwrap(), "{input}");
        child
    }

    fn shell(&self, command: &str) -> Command {
        let mut shell = self.caller.program(self.bin.join("sh"));
        shell.args(["-c", command]);
        shell
    }

    #[track_caller]
    fn run(&self, event: &str) -> Ran {
        self.run_with(event, &json!({}))
    }

    #[track_caller]
    fn run_with(&self, event: &str, more: &Value) -> Ran {
        ended(self.fire(event, more))
    }
}

fn ended(hook: Child) -> Ran {
    Ran::from(hook.wait_with_output().unwrap())
}

/// Asserts that the hook told Claude Code nothing and asked nothing of it.
#[track_caller]
fn silent(ran: Ran) {
    assert_eq!(ran.ok(), "");
}

/// An idle Session, and a proxy that shows when it listens.
fn watched(world: &World, shell: &Path) -> (Session, Proxy) {
    let mut session = Session::new(world, shell);
    let socket = world.side_socket("watched");
    let proxy = Proxy::start(&socket, &world.socket(), 0);
    session.caller = session.caller.through(&socket);
    (session, proxy)
}

/// The events in whose background a Session listens.
const IDLE: [&str; 3] = ["SessionStart", "Stop", "StopFailure"];

#[test]
fn an_idle_session_is_woken_by_mail() {
    for shell in shells() {
        let world = World::without_signs();
        world.participant("planner");
        let fixer = world.participant("fixer");
        let (session, proxy) = watched(&world, shell);
        for (listening, event) in (1..).zip(IDLE) {
            let hook = session.fire(event, &json!({}));
            proxy.until_listening(listening);
            let sent = fixer.request("planner", "Secret.");
            let woken = ended(hook).failed(2);
            assert!(woken.starts_with("New mail. "), "{event}: {woken}");
            assert!(
                woken.contains(&format!("\nmail: {sent} from fixer (Request)\n")),
                "{event}: {woken}"
            );
        }
    }
}

/// The events at which a working Session is told, while Claude Code waits for the hook.
const WORKING: [&str; 2] = ["UserPromptSubmit", "PostToolBatch"];

/// What a batch of tool calls looks like, with text in it that must not be taken for a field.
fn batch() -> Value {
    json!({"tool_calls": [{
        "tool_name": "Grep",
        "tool_input": {"pattern": "agent_id"},
        "tool_use_id": "toolu_1",
        "tool_response": "1\t{\"agent_id\":\"a1\"}\\\n2\t\"agent_id\": `$HOME` é",
    }]})
}

/// The Notice that a hook handed over as context.
#[track_caller]
fn context(event: &str, ran: Ran) -> String {
    let mut output: Value = serde_json::from_str(&ran.ok()).unwrap();
    let context = output["hookSpecificOutput"]["additionalContext"].take();
    assert_eq!(
        output,
        json!({"hookSpecificOutput": {"hookEventName": event, "additionalContext": null}})
    );
    context.as_str().unwrap().to_owned()
}

#[test]
fn a_working_session_is_told_in_its_context() {
    for shell in shells() {
        let world = World::new();
        world.participant("planner");
        let fixer = world.participant("fixer");
        let session = Session::new(&world, shell);
        for event in WORKING {
            silent(session.run_with(event, &batch()));
            let sent = fixer.request("planner", "Secret.");
            fixer.send("planner", "Secret too.");
            let told = context(event, session.run_with(event, &batch()));
            let lines: Vec<&str> = told.lines().collect();
            assert!(lines[0].starts_with("New mail. "), "{told}");
            assert_eq!(lines[1], format!("mail: {sent} from fixer (Request)"));
            assert!(lines[2].starts_with("mail: c"), "{told}");
            assert!(lines[3].starts_with("next: forge-broker read c"), "{told}");
            assert!(lines[4].starts_with("Read it now; you don't"), "{told}");
            assert_eq!(lines.len(), 5, "{told}");
            silent(session.run_with(event, &batch()));
        }
    }
}

impl Session {
    /// Has a stand-in take the place of `forge-broker`, note its arguments and then do this.
    fn stand_in(&self, then: &str) {
        fs::write(self.stand_in.join("then"), then).unwrap();
        self.put_broker(|broker| symlink(STAND_IN, broker).unwrap());
    }

    /// The calls that the stand-in was given since the last time.
    fn calls(&self) -> String {
        let calls = self.stand_in.join("calls");
        let given = fs::read_to_string(&calls).unwrap_or_default();
        fs::write(&calls, "").unwrap();
        given
    }
}

/// Every event the plugin has a hook for, and the call it makes. Esc fires `Interrupt`, which is
/// not among them.
const CALLS: [(&str, &str); 6] = [
    ("PostToolBatch", ""),
    ("SessionEnd", " --stop"),
    ("SessionStart", " --wait"),
    ("Stop", " --wait"),
    ("StopFailure", " --wait"),
    ("UserPromptSubmit", ""),
];

#[test]
fn each_event_makes_its_call_and_no_other_event_has_a_hook() {
    for shell in shells() {
        let world = World::without_daemon();
        let mut session = Session::new(&world, shell);
        let mut events: Vec<String> = session.hooks().into_iter().map(|hook| hook.0).collect();
        events.sort();
        assert_eq!(events, CALLS.map(|(event, _)| event));
        session.stand_in("exit 3");
        // It is an interactive run too if Claude Code does not say.
        for _ in 0..2 {
            for (event, call) in CALLS {
                silent(session.run(event));
                let call = format!("notices --session claude:session-of-planner{call}\n");
                assert_eq!(session.calls(), call, "{event}");
            }
            session.caller = session.caller.without_env("CLAUDE_CODE_SESSION_ATTENDED");
        }
    }
}

#[test]
fn a_headless_run_makes_no_call() {
    for shell in shells() {
        let world = World::without_daemon();
        let mut session = Session::new(&world, shell);
        session.stand_in("echo Told.");
        session.caller = session.caller.env("CLAUDE_CODE_SESSION_ATTENDED", "0");
        for (event, _) in CALLS {
            silent(session.run(event));
            assert_eq!(session.calls(), "", "{event}");
        }
    }
}

#[test]
fn a_subagent_does_not_use_up_the_notices_of_its_session() {
    for shell in shells() {
        let world = World::new();
        world.participant("planner");
        world.participant("fixer").send("planner", "Hello.");
        let session = Session::new(&world, shell);
        let mut input = batch();
        input["agent_id"] = json!("a0123456789abcdef");
        input["agent_type"] = json!("general-purpose");
        silent(session.run_with("PostToolBatch", &input));
        let told = context("PostToolBatch", session.run_with("PostToolBatch", &batch()));
        assert!(told.contains("\nmail: c1.1 from fixer\n"), "{told}");
    }
}

#[test]
fn a_prompt_and_the_end_of_the_session_each_end_the_listener() {
    for shell in shells() {
        let world = World::without_signs();
        let (session, proxy) = watched(&world, shell);
        for (listening, event) in (1..).zip(["UserPromptSubmit", "SessionEnd"]) {
            let listener = session.fire("Stop", &json!({}));
            proxy.until_listening(listening);
            silent(session.run(event));
            silent(ended(listener));
        }
    }
}

#[test]
fn the_listener_ends_when_claude_code_is_gone() {
    for shell in shells() {
        let world = World::without_signs();
        world.participant("planner");
        let (session, proxy) = watched(&world, shell);
        let mut listener = session.fire("Stop", &json!({}));
        proxy.until_listening(1);
        drop((listener.stdout.take(), listener.stderr.take()));
        assert_eq!(listener.wait().unwrap().code(), Some(0));

        // Mail that came since is not lost on it.
        world.participant("fixer").send("planner", "Hello.");
        let told = context("UserPromptSubmit", session.run("UserPromptSubmit"));
        assert!(told.contains("\nmail: c1.1 from fixer\n"), "{told}");
    }
}

#[test]
fn background_hooks_may_wake_the_session_for_weeks_and_the_others_hold_it_up_for_two_seconds() {
    let world = World::without_daemon();
    let session = Session::new(&world, shells()[0]);
    for event in IDLE {
        let hook = session.hook(event);
        assert_eq!(hook["async"], true, "{event}");
        assert_eq!(hook["asyncRewake"], true, "{event}");
        assert_eq!(hook["timeout"], 3_000_000, "{event}");
    }
    for event in WORKING {
        let hook = session.hook(event);
        assert_eq!(hook.get("async"), None, "{event}");
        assert_eq!(hook.get("asyncRewake"), None, "{event}");
        assert_eq!(hook["timeout"], 2, "{event}");
    }
    // Claude Code has a shorter limit of its own here, which a plugin cannot raise.
    let hook = session.hook("SessionEnd");
    assert_eq!(hook.get("async"), None);
    assert_eq!(hook.get("timeout"), None);
}

#[test]
fn a_call_that_fails_says_and_does_nothing() {
    for shell in shells() {
        let world = World::without_daemon();
        let mut session = Session::new(&world, shell);
        // Too old to know the command is a usage error, 2, as it is for a Session that has no ID.
        for code in [1, 2, 3, 4, 5, 6, 7, 101] {
            session.stand_in(&format!("echo 'usage: what is wrong' >&2; exit {code}"));
            for (event, _) in CALLS {
                silent(session.run(event));
            }
        }
        session.stand_in("kill -9 $$");
        for (event, _) in CALLS {
            silent(session.run(event));
        }
        // Not there at all.
        session.put_broker(|_| {});
        for (event, _) in CALLS {
            silent(session.run(event));
        }
        session.put_broker(|broker| {
            symlink(env!("CARGO_BIN_EXE_forge-broker"), broker).unwrap();
        });
        session.caller = session.caller.env("CLAUDE_CODE_SESSION_ID", "");
        for (event, _) in CALLS {
            silent(session.run(event));
        }
    }
}

#[test]
fn what_goes_wrong_beside_a_notice_is_not_said() {
    for shell in shells() {
        let world = World::without_daemon();
        let session = Session::new(&world, shell);
        session.stand_in("echo Told.; echo 'note: not confirmed' >&2");
        for event in IDLE {
            assert_eq!(session.run(event).failed(2), "Told.\n", "{event}");
        }
        for event in WORKING {
            assert_eq!(context(event, session.run(event)), "Told.\n", "{event}");
        }
    }
}

/// Claude Code ends a hook at its time limit, and takes nothing from it.
#[test]
fn a_broker_that_hangs_has_printed_nothing_when_its_time_is_over() {
    for shell in shells() {
        let world = World::without_daemon();
        let session = Session::new(&world, shell);
        session.stand_in("exec /bin/sleep 600");
        for event in WORKING.into_iter().chain(["SessionEnd"]) {
            let hook = session.fire(event, &json!({}));
            let deadline = Instant::now() + Duration::from_secs(30);
            while session.calls().is_empty() {
                assert!(Instant::now() < deadline, "{event} makes no call");
                thread::sleep(Duration::from_millis(5));
            }
            let group = rustix::process::Pid::from_child(&hook);
            rustix::process::kill_process_group(group, rustix::process::Signal::TERM).unwrap();
            let output = hook.wait_with_output().unwrap();
            assert_eq!((output.stdout, output.stderr), (vec![], vec![]), "{event}");
        }
    }
}

/// A JSON file of the repository.
fn repository_file(path: &str) -> Value {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    serde_json::from_str(&fs::read_to_string(root.join(path)).unwrap()).unwrap()
}

#[test]
fn the_marketplace_lists_the_plugin_where_it_is_and_neither_sets_a_version() {
    let marketplace = repository_file(".claude-plugin/marketplace.json");
    assert_eq!(marketplace["name"], "forge");
    let plugins = marketplace["plugins"].as_array().unwrap();
    assert_eq!(plugins.len(), 1);
    assert_eq!(plugins[0]["name"], "broker-notices");
    assert_eq!(plugins[0]["source"], "./crates/broker/adapters/claude");
    let plugin = repository_file("./crates/broker/adapters/claude/.claude-plugin/plugin.json");
    assert_eq!(plugin["name"], "broker-notices");
    for file in [&marketplace, &plugins[0], &plugin] {
        assert_eq!(file.get("version"), None);
    }
}
