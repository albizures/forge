//! A daemon in a temporary directory, and callers who run the real CLI against it with a chosen
//! working directory and environment.

mod herdr;
mod kinds;
mod process;
mod proxy;
mod shell;
mod workshop;

pub use herdr::{FakeHerdr, PANE, TAB};
pub use kinds::{Record, system_program};
pub use process::DaemonProcess;
pub use proxy::{Loses, Proxy};
pub use shell::Shell;
pub use workshop::FakeWorkshop;

use forge_crew::{Build, Daemon, DaemonConfig, Invocation, Limits};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::Write,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
};

/// A daemon, its directory and a home directory, all temporary.
pub struct World {
    daemon: Option<Daemon>,
    root: tempfile::TempDir,
}

impl World {
    pub fn new() -> Self {
        let mut world = Self::without_daemon();
        world.start(Limits::default());
        world
    }

    pub fn without_daemon() -> Self {
        let root = tempfile::tempdir().unwrap();
        for directory in ["work", "bin", "records"] {
            std::fs::create_dir(root.path().join(directory)).unwrap();
        }
        kinds::install(&root.path().join("bin"));
        let world = Self { daemon: None, root };
        // Both Kinds' default accounts trust the Callers' working directory, as after their user
        // started each there once.
        Self::trust(&world.root().join(".claude.json"), "claude", &world.work());
        std::fs::create_dir_all(world.root().join(".pi/agent")).unwrap();
        Self::trust(
            &world.root().join(".pi/agent/trust.json"),
            "pi",
            &world.work(),
        );
        world
    }

    /// The temporary directory everything is in, which is also the Callers' home.
    pub fn root(&self) -> PathBuf {
        self.root.path().canonicalize().unwrap()
    }

    /// Writes a Kind's trust file saying that its user trusts this folder.
    pub fn trust(file: &Path, kind: &str, folder: &Path) {
        let folder = folder.canonicalize().unwrap();
        let folder = folder.to_str().unwrap();
        let text = match kind {
            "claude" => serde_json::json!({"projects": {folder: {"hasTrustDialogAccepted": true}}}),
            _ => serde_json::json!({folder: true}),
        };
        std::fs::write(file, text.to_string()).unwrap();
    }

    /// Starts the daemon in this process, where its time limits can be shortened.
    pub fn start(&mut self, limits: Limits) {
        self.start_build(limits, Build::current());
    }

    pub fn start_build(&mut self, limits: Limits, build: Build) {
        assert!(self.daemon.is_none(), "this World already runs a daemon");
        self.daemon = Some(
            Daemon::start(DaemonConfig {
                directory: self.daemon_directory(),
                limits,
                build,
            })
            .unwrap(),
        );
    }

    pub fn stop(&mut self) {
        self.daemon.take().expect("a running daemon").stop();
    }

    pub fn daemon_directory(&self) -> PathBuf {
        self.root.path().join("daemon")
    }

    pub fn socket(&self) -> PathBuf {
        self.daemon_directory().join("crew.sock")
    }

    /// The Callers' working directory.
    pub fn work(&self) -> PathBuf {
        self.root.path().join("work")
    }

    /// What the fake Kind started for this Start recorded, once it has and, unless it was cued to
    /// exit, is alive.
    #[track_caller]
    pub fn record(&self, start: &str) -> Record {
        Record::wait(&self.records(), start, kinds::WAIT)
    }

    /// The same, but fails once this limit has passed.
    #[track_caller]
    pub fn record_within(&self, start: &str, limit: Duration) -> Record {
        Record::wait(&self.records(), start, limit)
    }

    fn records(&self) -> PathBuf {
        self.root.path().join("records")
    }

    /// A fake `workshop` on the Callers' `PATH`, standing for a Ready workshop `dev` whose
    /// project is the World's root, so that the Callers' `work` folder is in it.
    pub fn workshop(&self) -> FakeWorkshop {
        let state = self.root.path().join("workshop-state");
        std::fs::create_dir(&state).unwrap();
        let bin = self.root.path().join("bin");
        FakeWorkshop::install(&bin, &state, &self.root(), &bin)
    }

    /// Writes crew's `config.toml`.
    pub fn config(&self, text: &str) {
        std::fs::create_dir_all(self.daemon_directory()).unwrap();
        std::fs::write(self.daemon_directory().join("config.toml"), text).unwrap();
    }

    /// The socket of the World's herdr.
    pub fn herdr_socket(&self) -> PathBuf {
        self.root.path().join("herdr.sock")
    }

    /// A fake herdr on the World's socket whose panes have this shell. What it runs has the
    /// environment of [`World::person`] and the tab's own.
    pub fn herdr(&self, shell: &Shell) -> FakeHerdr {
        let herdr = FakeHerdr::new(&self.herdr_socket(), self.person().env);
        herdr.shell(shell);
        herdr
    }

    /// The Operator or an agent in a pane of the World's herdr, in workspace `w1`.
    pub fn in_herdr(&self) -> Caller {
        self.person()
            .env("HERDR_SOCKET_PATH", self.herdr_socket())
            .env("HERDR_WORKSPACE_ID", "w1")
            .env("HERDR_PANE_ID", "w1:p1")
    }

    /// The Operator or an agent in an ordinary shell, in a directory of its own.
    pub fn person(&self) -> Caller {
        Caller {
            env: BTreeMap::from([
                ("HOME".into(), self.root.path().into()),
                // Holds nothing that a test does not put there, so no test reaches a real program.
                ("PATH".into(), self.root.path().join("bin").into()),
                ("FORGE_CREW_DIR".into(), self.daemon_directory().into()),
                ("TZ".into(), "UTC".into()),
                ("FAKE_KIND_RECORDS".into(), self.records().into()),
            ]),
            directory: self.root.path().join("work"),
        }
    }
}

impl Drop for World {
    fn drop(&mut self) {
        kinds::end_all(&self.records());
    }
}

/// Whoever runs a command: an environment of its own, holding nothing from the test process.
#[derive(Clone)]
pub struct Caller {
    env: BTreeMap<OsString, OsString>,
    directory: PathBuf,
}

impl Caller {
    pub fn env(mut self, name: &str, value: impl Into<OsString>) -> Self {
        self.env.insert(name.into(), value.into());
        self
    }

    /// The real binary, ready to run as this caller.
    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_forge-crew"));
        command
            .args(args)
            .env_clear()
            .envs(&self.env)
            .current_dir(&self.directory)
            .stdin(Stdio::null());
        command
    }

    /// Runs the real binary.
    pub fn run(&self, args: &[&str]) -> Ran {
        Ran::from(self.command(args).output().unwrap())
    }

    /// Runs the real binary with this on its standard input.
    pub fn run_input(&self, args: &[&str], input: &str) -> Ran {
        let mut child = self
            .command(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(input.as_bytes()).unwrap();
        drop(stdin);
        Ran::from(child.wait_with_output().unwrap())
    }

    /// Runs the real binary with `--json` and returns what it printed on success.
    #[track_caller]
    pub fn json(&self, args: &[&str]) -> Value {
        let ran = self.run(&[args, &["--json"]].concat());
        serde_json::from_str(&ran.ok()).unwrap()
    }

    /// Runs the same CLI through the library, where its time limits can be shortened.
    pub fn run_with(&self, limits: Limits, args: &[&str]) -> Ran {
        self.run_build(limits, Build::current(), args)
    }

    pub fn run_build(&self, limits: Limits, build: Build, args: &[&str]) -> Ran {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = forge_crew::run(
            Invocation {
                args: std::iter::once("forge-crew")
                    .chain(args.iter().copied())
                    .map(Into::into)
                    .collect(),
                env: self.env.clone(),
                directory: Some(self.directory.clone()),
                limits,
                build,
            },
            &mut stdout,
            &mut stderr,
        );
        Ran {
            code: code.into(),
            stdout: String::from_utf8(stdout).unwrap(),
            stderr: String::from_utf8(stderr).unwrap(),
        }
    }
}

/// Limits a test can wait out.
pub fn short() -> Limits {
    Limits {
        unavailable: Duration::from_millis(300),
        database: Duration::from_millis(100),
        ..Limits::default()
    }
}

/// What a command did, as its caller sees it.
#[derive(Debug)]
pub struct Ran {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl From<Output> for Ran {
    fn from(output: Output) -> Self {
        Self {
            code: output.status.code().expect("an exit code"),
            stdout: String::from_utf8(output.stdout).unwrap(),
            stderr: String::from_utf8(output.stderr).unwrap(),
        }
    }
}

impl Ran {
    /// Asserts success with nothing on standard error, and returns standard output.
    #[track_caller]
    pub fn ok(self) -> String {
        assert_eq!((self.code, self.stderr.as_str()), (0, ""), "{self:?}");
        self.stdout
    }

    /// Asserts this exit code with nothing on standard output, and returns standard error.
    #[track_caller]
    pub fn failed(self, code: i32) -> String {
        assert_eq!((self.code, self.stdout.as_str()), (code, ""), "{self:?}");
        self.stderr
    }

    /// Asserts a failure with this word and exit code, as printed with `--json`: the JSON error
    /// on standard output and the same word on standard error. Returns the message.
    #[track_caller]
    pub fn refused_json(self, code: i32, word: &str) -> String {
        assert_eq!(self.code, code, "{self:?}");
        let error: Value = serde_json::from_str(&self.stdout).unwrap();
        assert_eq!(error["error"]["word"], word, "{self:?}");
        assert_eq!(error.as_object().unwrap().len(), 1, "{self:?}");
        let message = error["error"]["message"].as_str().unwrap().to_owned();
        let said = format!("forge-crew: {word}: {message}\n");
        assert!(self.stderr.starts_with(&said), "{self:?}");
        message
    }

    /// Asserts a failure with this word and exit code in human output. Returns the message.
    #[track_caller]
    pub fn refused(self, code: i32, word: &str) -> String {
        let stderr = self.failed(code);
        let prefix = format!("forge-crew: {word}: ");
        let rest = stderr.strip_prefix(&prefix);
        rest.unwrap_or_else(|| panic!("not {word}: {stderr}"))
            .to_owned()
    }
}

/// A path as an argument.
pub fn arg(path: &Path) -> &str {
    path.to_str().unwrap()
}
