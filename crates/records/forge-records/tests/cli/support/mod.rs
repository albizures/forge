//! A daemon in a temporary directory, a temporary Workspace with a Project, and callers who run
//! the real CLI against them with a chosen working directory and environment.
#![allow(dead_code)] // Each test module uses the parts it needs.

mod process;

pub use process::DaemonProcess;

use forge_records_cli::{Build, Client, Failure, Invocation, Limits, Restored, Server};
use forge_records_server::{Daemon, DaemonConfig};
use jsonrpsee::core::client::ClientT;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    time::Duration,
};

/// The build the binary is, as the tests' in-process daemons and CLIs are built too.
pub fn build() -> Build {
    // Only the binary's build script records the commit, and its `--version` shows the short one.
    let version = Command::new(env!("CARGO_BIN_EXE_forge-records"))
        .arg("contract")
        .arg("identity")
        .env_clear()
        .output()
        .unwrap();
    let identity: Value = serde_json::from_slice(&version.stdout).unwrap();
    Build {
        version: identity["version"].as_str().unwrap().to_owned(),
        commit: identity["commit"].as_str().unwrap().to_owned(),
        dirty: identity["dirty"].as_bool().unwrap(),
        protocol: forge_records_cli::PROTOCOL,
        schema: forge_records_server::SCHEMA,
    }
}

/// A daemon, its directory and a home directory, all temporary.
pub struct World {
    daemon: Option<Daemon>,
    root: tempfile::TempDir,
}

impl World {
    pub fn new() -> Self {
        let mut world = Self::without_daemon();
        world.start();
        world
    }

    pub fn without_daemon() -> Self {
        let root = tempfile::tempdir().unwrap();
        for directory in ["work", "bin"] {
            std::fs::create_dir(root.path().join(directory)).unwrap();
        }
        Self { daemon: None, root }
    }

    /// Starts the daemon in this process.
    pub fn start(&mut self) {
        self.start_build(build());
    }

    pub fn start_build(&mut self, build: Build) {
        assert!(self.daemon.is_none(), "this World already runs a daemon");
        self.daemon = Some(
            Daemon::start(DaemonConfig {
                directory: self.daemon_directory(),
                build,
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
        self.daemon_directory().join("records.sock")
    }

    pub fn database(&self) -> PathBuf {
        self.daemon_directory().join("records.sqlite3")
    }

    /// Starts the daemon as its own process instead.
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
                ("FORGE_RECORDS_DIR".into(), self.daemon_directory().into()),
                ("TZ".into(), "UTC".into()),
            ]),
            directory: self.root.path().join("work"),
        }
    }

    /// The typed contract's client, as the CLI has it.
    pub fn client(&self) -> Client {
        Client::on_socket(self.socket(), short(), build())
    }

    /// Calls a method by name, as only a test may, and returns how it failed.
    pub fn rpc(&self, method: &str, params: Value) -> jsonrpsee::core::client::Error {
        runtime()
            .block_on(
                self.client()
                    .request::<Value, _>(method, jsonrpsee::rpc_params![params]),
            )
            .unwrap_err()
    }
}

/// A runtime for a test's own calls.
pub fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// Whoever runs a command: an environment of its own, holding nothing from the test process.
#[derive(Clone)]
pub struct Caller {
    env: BTreeMap<OsString, OsString>,
    directory: PathBuf,
}

/// `daemon run` is never run in-process.
struct NoServer;

impl Server for NoServer {
    fn run_daemon(&self, _: PathBuf, _: Option<&OsStr>) -> Result<(), Failure> {
        panic!("tests run `daemon run` as a process")
    }

    fn restore(&self, _: PathBuf) -> Result<Restored, Failure> {
        panic!("tests run `contract restore` as a process")
    }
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

    pub fn directory(&self) -> &Path {
        &self.directory
    }

    /// The real binary, ready to run as this caller.
    pub fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_forge-records"));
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
        self.run_build(limits, build(), args)
    }

    pub fn run_build(&self, limits: Limits, build: Build, args: &[&str]) -> Ran {
        let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
        let code = forge_records_cli::run(
            Invocation {
                args: std::iter::once("forge-records")
                    .chain(args.iter().copied())
                    .map(Into::into)
                    .collect(),
                env: self.env.clone(),
                directory: Some(self.directory.clone()),
                limits,
                build,
                server: &NoServer,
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
        let said = format!("forge-records: {word}: {message}\n");
        assert!(self.stderr.starts_with(&said), "{self:?}");
        message
    }

    /// Asserts a failure with this word and exit code in human output. Returns the message.
    #[track_caller]
    pub fn refused(self, code: i32, word: &str) -> String {
        let stderr = self.failed(code);
        let prefix = format!("forge-records: {word}: ");
        let rest = stderr.strip_prefix(&prefix);
        rest.unwrap_or_else(|| panic!("not {word}: {stderr}"))
            .to_owned()
    }
}

/// A path as an argument.
pub fn arg(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// Runs git in `directory`, with no configuration of the machine's.
pub fn git(directory: &Path, args: &[&str]) {
    let output = Command::new("git")
        .arg("-C")
        .arg(directory)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

/// A main git checkout at `root` with an `origin`, as a Project needs today.
pub fn repository(root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    git(root, &["init", "-q"]);
    git(
        root,
        &["remote", "add", "origin", "https://example.test/repo.git"],
    );
    git(
        root,
        &[
            "-c",
            "user.name=Test",
            "-c",
            "user.email=test@example.test",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "base",
        ],
    );
}

/// A Workspace `test` rooted at `<root>/workspace` with one Project `test/api`, served by a
/// daemon and driven by the real CLI with `--workspace test --json`.
pub struct Board {
    pub world: World,
    caller: Caller,
}

impl Board {
    pub fn new() -> Self {
        Self::on(World::new())
    }

    /// Registers the Workspace and the Project on a running daemon.
    pub fn on(world: World) -> Self {
        let workspace = world.root().join("workspace");
        let project = workspace.join("api");
        repository(&project);
        let caller = world.person();
        caller.json(&["workspace", "add", "test", "--root", arg(&workspace)]);
        caller.json(&[
            "add",
            "project",
            arg(&project),
            "api",
            "--workspace",
            "test",
        ]);
        Self { world, caller }
    }

    pub fn project_root(&self) -> PathBuf {
        self.world.root().join("workspace").join("api")
    }

    pub fn caller(&self) -> &Caller {
        &self.caller
    }

    /// Runs a command with `--workspace test --json`.
    pub fn forge(&self, args: &[&str]) -> Output {
        self.caller
            .command(args)
            .args(["--workspace", "test", "--json"])
            .output()
            .unwrap()
    }

    /// Runs a command with `--workspace test`, for its output for people.
    pub fn human(&self, args: &[&str]) -> Output {
        self.caller
            .command(args)
            .args(["--workspace", "test"])
            .output()
            .unwrap()
    }

    #[track_caller]
    pub fn json(&self, args: &[&str]) -> Value {
        let output = self.forge(args);
        assert!(
            output.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }

    /// Runs a command that must fail and returns what it printed on stderr.
    #[track_caller]
    pub fn refused(&self, args: &[&str]) -> String {
        let output = self.forge(args);
        assert!(!output.status.success(), "{args:?} succeeded: {output:?}");
        String::from_utf8_lossy(&output.stderr).into_owned()
    }

    pub fn open(&self, args: &[&str]) -> String {
        self.json(args)["id"].as_u64().unwrap().to_string()
    }

    pub fn task(&self, body: &str) -> String {
        self.open(&["task", "open", "--body", body, "--project", "test/api"])
    }

    pub fn spec(&self, body: &str) -> String {
        self.open(&["spec", "open", "--body", body, "--project", "test/api"])
    }

    pub fn under_spec(&self, spec: &str, body: &str) -> String {
        self.open(&["task", "under-spec", "--spec", spec, "--body", body])
    }

    pub fn generic(&self, body: &str) -> String {
        self.open(&["record", "open", "--body", body, "--no-projects"])
    }

    pub fn show(&self, record: &str) -> Value {
        self.json(&["record", "show", record])
    }

    pub fn status(&self, record: &str) -> String {
        self.show(record)["status"].as_str().unwrap().into()
    }

    pub fn updates(&self, record: &str) -> Vec<Value> {
        self.json(&["record", "updates", record])["updates"]
            .as_array()
            .unwrap()
            .clone()
    }

    pub fn start(&self, record: &str) {
        self.json(&["record", "start", record]);
    }

    pub fn done(&self, record: &str) {
        self.json(&["record", "done", record]);
    }

    /// Makes `from` wait for `to`.
    pub fn relate(&self, from: &str, to: &str) -> Value {
        self.json(&["record", "relate", from, "--kind", "waits-for", "--to", to])
    }

    pub fn rpc(&self, method: &str, params: Value) -> jsonrpsee::core::client::Error {
        self.world.rpc(method, params)
    }

    pub fn stop(mut self) {
        self.world.stop();
    }
}
