//! A daemon in a temporary directory, and callers who run the real CLI against it.

mod identity;
mod process;
mod proxy;
mod recorder;

pub use identity::{TestIssuer, principal};
pub use process::DaemonProcess;
pub use proxy::Proxy;
pub use recorder::{body, post, record, refused_as_other_content};

use forge_broker::{Build, Daemon, DaemonConfig, Failure, Invocation, Limits};
use std::{
    collections::BTreeMap,
    ffi::{OsStr, OsString},
    io::{Cursor, Write},
    os::unix::fs::DirBuilderExt,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    time::{Duration, Instant},
};

/// Asks for the Notices of the Claude Session that [`World::participant`] registers as planner, as
/// an adapter does, which has no identity of its own.
pub const NOTICES: [&str; 3] = ["notices", "--session", "claude:session-of-planner"];

/// Listens for them.
pub const LISTEN: [&str; 4] = [NOTICES[0], NOTICES[1], NOTICES[2], "--wait"];

/// Ends what listens for them.
pub const STOP: [&str; 4] = [NOTICES[0], NOTICES[1], NOTICES[2], "--stop"];

/// Returns once this finds nothing amiss any more.
#[track_caller]
pub fn until(mut check: impl FnMut() -> Result<(), String>) {
    let deadline = Instant::now() + Duration::from_secs(30);
    while let Err(amiss) = check() {
        assert!(Instant::now() < deadline, "{amiss}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A daemon, its directory and a home directory, all temporary.
pub struct World {
    daemon: Option<Daemon>,
    root: tempfile::TempDir,
}

impl World {
    pub fn new() -> Self {
        Self::with_limits(Limits::default())
    }

    pub fn with_limits(limits: Limits) -> Self {
        let mut world = Self::without_daemon();
        world.start(limits);
        world
    }

    /// One whose daemon looks at a pending wait only when something changes, or its time is over.
    pub fn without_signs() -> Self {
        Self::with_limits(Limits {
            sign: Duration::from_secs(600),
            ..Limits::default()
        })
    }

    pub fn without_daemon() -> Self {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("work")).unwrap();
        std::fs::create_dir(root.path().join("bin")).unwrap();
        Self { daemon: None, root }
    }

    /// Starts the daemon in this process, where its time limits can be shortened.
    pub fn start(&mut self, limits: Limits) {
        self.start_build(limits, Build::current());
    }

    pub fn start_build(&mut self, limits: Limits, build: Build) {
        self.try_start(limits, build).unwrap();
    }

    /// Starts the daemon in this process, or says why it would not start.
    pub fn try_start(&mut self, limits: Limits, build: Build) -> Result<(), Failure> {
        assert!(self.daemon.is_none(), "this World already runs a daemon");
        self.daemon = Some(Daemon::start(DaemonConfig {
            directory: self.daemon_directory(),
            limits,
            build,
        })?);
        Ok(())
    }

    /// Writes the daemon's `config.toml`, which it reads when it starts.
    pub fn write_config(&self, text: &str) {
        let directory = self.daemon_directory();
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&directory)
            .unwrap();
        std::fs::write(directory.join("config.toml"), text).unwrap();
    }

    /// A World whose daemon also listens on the Restricted Socket, trusting this Issuer. The
    /// daemon starts with the socket off, so that the Operator can trust the Issuer first.
    pub fn restricted(issuer: &TestIssuer) -> Self {
        let mut world = Self::new();
        world.trust(issuer);
        world.stop();
        world.write_config("[restricted]\nenabled = true\n");
        world.start(Limits::default());
        world
    }

    /// Has the Operator trust this Issuer.
    #[track_caller]
    pub fn trust(&self, issuer: &TestIssuer) {
        self.person()
            .run(&["trust", "add", &issuer.public(), "--operator"])
            .ok();
    }

    pub fn restricted_socket(&self) -> PathBuf {
        self.daemon_directory().join("restricted.sock")
    }

    /// A process holding this Identity Token in `FORGE_IDENTITY`, in a Place whose
    /// `FORGE_BROKER_DIR` has the Restricted Socket as `broker.sock`, as a Workshop's tunnel lays it.
    pub fn token_holder(&self, token: &str) -> Caller {
        let place = tempfile::tempdir_in(self.root.path()).unwrap().keep();
        std::os::unix::fs::symlink(self.restricted_socket(), place.join("broker.sock")).unwrap();
        self.person()
            .env("FORGE_BROKER_DIR", place)
            .env("FORGE_IDENTITY", token)
    }

    /// The only directory on a caller's `PATH`, empty until a test puts something there.
    pub fn bin(&self) -> PathBuf {
        self.root.path().join("bin")
    }

    pub fn stop(&mut self) {
        self.daemon.take().expect("a running daemon").stop();
    }

    pub fn root(&self) -> &Path {
        self.root.path()
    }

    pub fn daemon_directory(&self) -> PathBuf {
        self.root.path().join("broker")
    }

    /// Returns once `participants` shows whether this Participant has a pending wait as expected.
    #[track_caller]
    pub fn until_waiting(&self, name: &str, expected: bool) {
        self.until_shown(name, 2, expected);
    }

    /// Returns once `participants` shows whether this Participant takes Notices as expected.
    #[track_caller]
    pub fn until_taking_notices(&self, name: &str, expected: bool) {
        self.until_shown(name, 1, expected);
    }

    /// Returns once `participants` shows this in a Participant's column, counted from the last.
    #[track_caller]
    fn until_shown(&self, name: &str, column: usize, expected: bool) {
        let expected = if expected { "yes" } else { "no" };
        until(|| {
            let listed = self.person().run(&["participants"]).ok();
            let shown = listed.lines().find_map(|line| {
                let mut cells = line.split_whitespace();
                (cells.next() == Some(name)).then(|| cells.nth_back(column).unwrap())
            });
            if shown == Some(expected) {
                return Ok(());
            }
            Err(format!("not {expected}: {listed}"))
        });
    }

    pub fn socket(&self) -> PathBuf {
        self.daemon_directory().join("broker.sock")
    }

    /// A socket at `broker.sock` in a new directory of this name, for something that stands in for
    /// the daemon. A caller reaches it [`through`](Caller::through) that directory.
    pub fn side_socket(&self, name: &str) -> PathBuf {
        let directory = self.root.path().join(name);
        std::fs::create_dir(&directory).unwrap();
        directory.join("broker.sock")
    }

    /// A way to a daemon's socket that shows when a `notices --wait` is listening.
    pub fn way_to(&self, daemon: &Path) -> (PathBuf, Proxy) {
        let socket = self.side_socket("watched");
        let proxy = Proxy::start(&socket, daemon, 0);
        (socket, proxy)
    }

    /// An adapter that goes such a way to this daemon.
    pub fn watched(&self) -> (Caller, Proxy) {
        let (socket, proxy) = self.way_to(&self.socket());
        (self.person().through(&socket), proxy)
    }

    /// Starts the daemon as its own process instead, with the real time limits.
    pub fn daemon_process(&self) -> DaemonProcess {
        let directory = self.daemon_directory();
        DaemonProcess::start(&self.person(), &["--dir", directory.to_str().unwrap()])
    }

    /// A caller with no identity, as a person in an ordinary shell.
    pub fn person(&self) -> Caller {
        Caller {
            env: BTreeMap::from([
                ("HOME".into(), self.root.path().into()),
                // Holds nothing that a test does not put there, so no test reaches a real program.
                ("PATH".into(), self.bin().into()),
                ("FORGE_BROKER_DIR".into(), self.daemon_directory().into()),
                ("TZ".into(), "UTC".into()),
            ]),
            directory: self.root.path().join("work"),
        }
    }

    pub fn claude(&self, session: &str) -> Caller {
        self.person()
            .env("AI_AGENT", "claude-code_2-1-333_agent")
            .env("CLAUDE_CODE_SESSION_ID", session)
    }

    pub fn pi(&self, session: &str) -> Caller {
        self.person()
            .env("AI_AGENT", "pi")
            .env("PI_SESSION_ID", session)
    }

    /// A Claude Session registered under this Name.
    #[track_caller]
    pub fn participant(&self, name: &str) -> Caller {
        let participant = self.claude(&format!("session-of-{name}"));
        participant.run(&["register", "--name", name]).ok();
        participant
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

    /// Points `FORGE_BROKER_DIR` at the directory of this socket, which must be `broker.sock`.
    pub fn through(self, socket: &Path) -> Self {
        assert_eq!(
            socket.file_name().unwrap(),
            "broker.sock",
            "{}",
            socket.display()
        );
        self.env("FORGE_BROKER_DIR", socket.parent().unwrap())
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
        let mut command = self.program(env!("CARGO_BIN_EXE_forge-broker"));
        command.args(args);
        command
    }

    /// Another program, ready to run as this caller.
    pub fn program(&self, program: impl AsRef<OsStr>) -> Command {
        let mut command = Command::new(program);
        command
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

    /// Starts the real binary, which goes on by itself.
    pub fn start(&self, args: &[&str]) -> Started {
        let mut command = self.command(args);
        let command = command.stdout(Stdio::piped()).stderr(Stdio::piped());
        Started(Some(command.spawn().unwrap()))
    }

    /// Runs the real binary with this text on standard input.
    pub fn run_input(&self, args: &[&str], input: impl AsRef<[u8]>) -> Ran {
        let mut command = self.command(args);
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        let mut child = command.spawn().unwrap();
        // A command that refuses its arguments, or text that is too long, may not read it all.
        let _ = child.stdin.take().unwrap().write_all(input.as_ref());
        Ran::from(child.wait_with_output().unwrap())
    }

    /// Sends a Message, asserts that it was stored, and returns its reference.
    #[track_caller]
    pub fn send(&self, target: &str, body: &str) -> String {
        let sent = self.run_input(&["send", target], body).ok();
        sent.split_whitespace().nth(1).unwrap().to_owned()
    }

    /// The same for a Request.
    #[track_caller]
    pub fn request(&self, target: &str, body: &str) -> String {
        let sent = self.run_input(&["send", target, "--request"], body).ok();
        assert!(sent.contains(" as a Request"), "{sent}");
        sent.split_whitespace().nth(1).unwrap().to_owned()
    }

    /// Runs the same CLI through the library, where its time limits can be shortened.
    pub fn run_with(&self, limits: Limits, args: &[&str]) -> Ran {
        self.run_build(limits, Build::current(), args)
    }

    pub fn run_build(&self, limits: Limits, build: Build, args: &[&str]) -> Ran {
        self.run_build_input(limits, build, args, "")
    }

    pub fn run_build_input(&self, limits: Limits, build: Build, args: &[&str], input: &str) -> Ran {
        let mut stdout = Vec::new();
        let (code, stderr) = self.run_into(limits, build, args, input, &mut stdout);
        Ran {
            code,
            stdout: String::from_utf8(stdout).unwrap(),
            stderr,
        }
    }

    /// The same, writing its output here. Returns the exit code and standard error.
    pub fn run_into(
        &self,
        limits: Limits,
        build: Build,
        args: &[&str],
        input: &str,
        stdout: &mut dyn Write,
    ) -> (i32, String) {
        let mut stderr = Vec::new();
        let code = forge_broker::run(
            Invocation {
                args: std::iter::once("forge-broker")
                    .chain(args.iter().copied())
                    .map(Into::into)
                    .collect(),
                env: self.env.clone(),
                directory: Some(self.directory.clone()),
                stdin: Box::new(Cursor::new(input.to_owned())),
                output: None,
                limits,
                build,
            },
            stdout,
            &mut stderr,
        );
        (code.into(), String::from_utf8(stderr).unwrap())
    }
}

/// A command that may not have ended.
pub struct Started(Option<Child>);

impl Started {
    /// Returns once it has ended.
    pub fn end(mut self) -> Ran {
        Ran::from(self.0.take().unwrap().wait_with_output().unwrap())
    }

    pub fn kill(mut self) {
        let mut child = self.0.take().unwrap();
        child.kill().unwrap();
        child.wait().unwrap();
    }
}

impl Drop for Started {
    fn drop(&mut self) {
        if let Some(mut child) = self.0.take() {
            // Both fail only for a process that has already ended.
            let _ = child.kill();
            let _ = child.wait();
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

    /// Asserts this exit code with nothing on standard output, and returns standard error.
    #[track_caller]
    pub fn failed(self, code: i32) -> String {
        assert_eq!((self.code, self.stdout.as_str()), (code, ""), "{self:?}");
        self.stderr
    }
}

/// Output with the time in each Message's header replaced by `TIME`.
pub fn untimed(output: &str) -> String {
    output
        .split_inclusive('\n')
        .map(|line| match line.strip_prefix("--- ") {
            Some(header) => {
                let (rest, time) = header.trim_end().rsplit_once("  ").unwrap();
                assert!(time.len() >= 5 && time.contains(':'), "{line}");
                format!("--- {rest}  TIME\n")
            }
            None => line.to_owned(),
        })
        .collect()
}
