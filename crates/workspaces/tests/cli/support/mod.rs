//! A daemon in a temporary directory, temporary Workspace Roots, and callers who run the real CLI
//! against them with a chosen working directory and environment.

mod fault;
mod git;
mod process;

pub use fault::{Fault, GitWrapper, INJECTED};
pub use git::{branch, git, repository};
pub use process::DaemonProcess;

use forge_workspaces::{Build, Daemon, DaemonConfig, Invocation, Limits};
use serde_json::Value;
use std::{
    collections::BTreeMap,
    ffi::OsString,
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
};

/// A daemon, its directory, a home directory and Workspace Roots, all temporary.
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
        for directory in ["work", "bin", "roots"] {
            std::fs::create_dir(root.path().join(directory)).unwrap();
        }
        Self { daemon: None, root }
    }

    /// Starts the daemon in this process, where its time limits can be shortened.
    pub fn start(&mut self, limits: Limits) {
        self.start_build(limits, Build::current());
    }

    pub fn start_build(&mut self, limits: Limits, build: Build) {
        self.launch(limits, build, None);
    }

    /// Starts the daemon in this process with another git program, such as a wrapper.
    pub fn start_with_git(&mut self, git: &Path) {
        self.launch(Limits::default(), Build::current(), Some(git.to_owned()));
    }

    fn launch(&mut self, limits: Limits, build: Build, git: Option<PathBuf>) {
        assert!(self.daemon.is_none(), "this World already runs a daemon");
        self.daemon = Some(
            Daemon::start(DaemonConfig {
                directory: self.daemon_directory(),
                limits,
                build,
                git,
            })
            .unwrap(),
        );
    }

    pub fn stop(&mut self) {
        self.daemon.take().expect("a running daemon").stop();
    }

    /// The temporary directory everything is in, with no links.
    pub fn root(&self) -> PathBuf {
        self.root.path().canonicalize().unwrap()
    }

    pub fn daemon_directory(&self) -> PathBuf {
        self.root.path().join("daemon")
    }

    pub fn socket(&self) -> PathBuf {
        self.daemon_directory().join("workspaces.sock")
    }

    /// A new directory that can be a Workspace Root, by its real path.
    pub fn new_root(&self, name: &str) -> PathBuf {
        let root = self.root().join("roots").join(name);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    /// Starts the daemon as its own process instead, with the real time limits.
    pub fn daemon_process(&self) -> DaemonProcess {
        let directory = self.daemon_directory();
        DaemonProcess::start(&self.person(), &["--dir", directory.to_str().unwrap()])
    }

    /// The Operator or an agent in an ordinary shell, in a directory of its own.
    pub fn person(&self) -> Caller {
        Caller {
            env: BTreeMap::from([
                ("HOME".into(), self.root.path().into()),
                // Holds nothing that a test does not put there, so no test reaches a real program.
                ("PATH".into(), self.root.path().join("bin").into()),
                (
                    "FORGE_WORKSPACES_DIR".into(),
                    self.daemon_directory().into(),
                ),
                ("TZ".into(), "UTC".into()),
            ]),
            directory: self.root.path().join("work"),
        }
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

    pub fn without_env(mut self, name: &str) -> Self {
        self.env.remove(&OsString::from(name));
        self
    }

    pub fn in_directory(mut self, directory: impl Into<PathBuf>) -> Self {
        self.directory = directory.into();
        self
    }

    /// The real binary, ready to run as this caller.
    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_forge-workspaces"));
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
        let code = forge_workspaces::run(
            Invocation {
                args: std::iter::once("forge-workspaces")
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
        answer: Duration::from_millis(600),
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

    /// Asserts success, where standard error may hold what a Setup Hook printed, and returns
    /// standard output and standard error.
    #[track_caller]
    pub fn succeeded(self) -> (String, String) {
        assert_eq!(self.code, 0, "{self:?}");
        (self.stdout, self.stderr)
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
        let said = format!("forge-workspaces: {word}: {message}\n");
        assert!(self.stderr.starts_with(&said), "{self:?}");
        message
    }

    /// Asserts a failure with this word and exit code in human output. Returns the message.
    #[track_caller]
    pub fn refused(self, code: i32, word: &str) -> String {
        let stderr = self.failed(code);
        let prefix = format!("forge-workspaces: {word}: ");
        let rest = stderr.strip_prefix(&prefix);
        rest.unwrap_or_else(|| panic!("not {word}: {stderr}"))
            .to_owned()
    }
}

/// A path as an argument.
pub fn arg(path: &Path) -> &str {
    path.to_str().unwrap()
}
