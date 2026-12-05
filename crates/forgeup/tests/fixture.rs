//! The fixture Tool, `forge-fixture`, driven as a process through the builds tests make.

mod support;

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use forge_tool_contract::client::{self, NotAnswering};
use forge_tool_contract::{Identity, Status};
use rustix::process::{Pid, Signal, kill_process};
use support::fixture::{
    Build, FIXTURE, fixture_build, read_backups, read_store, write_backup, write_store,
};

const TIMEOUT: Duration = Duration::from_secs(10);

fn identity_of(build: &Build) -> Identity {
    Identity {
        name: "fixture".to_owned(),
        version: build.version.clone(),
        commit: build.commit.clone(),
        dirty: build.dirty,
        contract: 1,
    }
}

#[test]
fn without_a_trailer_the_fixture_reports_the_default_identity() {
    let identity = client::identity(FIXTURE.as_ref(), TIMEOUT).expect("identity");

    assert_eq!(identity, identity_of(&Build::default()));
}

#[test]
fn a_build_reports_the_identity_in_its_trailer_even_after_being_copied() {
    let build = Build {
        version: "2.3.4".to_owned(),
        commit: "abcdefabcdefabcdefabcdefabcdefabcdefabcd".to_owned(),
        dirty: true,
        ..Build::default()
    };
    let fixture = fixture_build(&build);
    let copies = tempfile::tempdir().expect("tempdir");
    let copy = copies.path().join("forge-fixture");
    support::fixture::install_executable(&std::fs::read(fixture.path()).expect("read"), &copy);

    let of_original = client::identity_output(fixture.path(), TIMEOUT).expect("identity");
    let of_copy = client::identity_output(&copy, TIMEOUT).expect("identity of the copy");

    assert_eq!(of_original.identity, identity_of(&build));
    assert_eq!(of_copy.stdout, of_original.stdout);
}

/// A `daemon run` of a fixture build, killed on drop if it still runs.
struct Daemon {
    child: Child,
    socket: PathBuf,
}

impl Daemon {
    fn spawn(binary: &Path, dir: &Path) -> Self {
        let child = Command::new(binary)
            .args(["daemon", "run", "--dir"])
            .arg(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .expect("spawn daemon run");
        Self {
            child,
            socket: dir.join("fixture.sock"),
        }
    }

    /// Polls the status query until the daemon answers, or panics if it exits first.
    fn ready(&mut self) -> Status {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            match client::status(&self.socket, TIMEOUT) {
                Ok(status) => return status,
                Err(NotAnswering::NoSocket | NotAnswering::Refused) => {}
                Err(other) => panic!("the daemon answered badly: {other}"),
            }
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                panic!("the daemon exited with {status} before answering");
            }
            assert!(Instant::now() < deadline, "the daemon never answered");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn signal(&self, signal: Signal) {
        let pid = Pid::from_raw(i32::try_from(self.child.id()).expect("a pid")).expect("a pid");
        kill_process(pid, signal).expect("signal the daemon");
    }

    /// Waits for the daemon to exit, or panics after `TIMEOUT`.
    fn exit(&mut self) -> ExitStatus {
        let deadline = Instant::now() + TIMEOUT;
        loop {
            if let Some(status) = self.child.try_wait().expect("try_wait") {
                return status;
            }
            assert!(Instant::now() < deadline, "the daemon did not exit");
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Whether the daemon is still running after `wait`.
    fn still_running_after(&mut self, wait: Duration) -> bool {
        std::thread::sleep(wait);
        self.child.try_wait().expect("try_wait").is_none()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn mode(path: &Path) -> u32 {
    fs::symlink_metadata(path)
        .expect("stat")
        .permissions()
        .mode()
        & 0o777
}

#[test]
fn daemon_run_makes_its_directory_and_answers_the_status_query_with_its_identity() {
    let data = tempfile::tempdir().expect("tempdir");
    let dir = data.path().join("fixture");
    let build = Build {
        version: "3.0.0".to_owned(),
        ..Build::default()
    };
    let fixture = fixture_build(&build);

    let mut daemon = Daemon::spawn(fixture.path(), &dir);
    let status = daemon.ready();

    assert_eq!(status.identity, identity_of(&build));
    assert_eq!(mode(&dir), 0o700);
    assert_eq!(mode(&dir.join("fixture.sock")), 0o600);
    assert_eq!(read_store(&dir), Some(build.schema));
}

#[test]
fn sigterm_and_sigint_stop_the_daemon_cleanly_and_release_its_lock() {
    let data = tempfile::tempdir().expect("tempdir");
    for signal in [Signal::TERM, Signal::INT] {
        let mut daemon = Daemon::spawn(FIXTURE.as_ref(), data.path());
        daemon.ready();

        daemon.signal(signal);

        assert_eq!(daemon.exit().code(), Some(0), "after {signal:?}");
        assert!(!daemon.socket.exists(), "the socket outlived {signal:?}");
    }
}

#[test]
fn a_build_that_ignores_sigterm_keeps_running_after_it() {
    let data = tempfile::tempdir().expect("tempdir");
    let fixture = fixture_build(&Build {
        ignore_sigterm: true,
        ..Build::default()
    });
    let mut daemon = Daemon::spawn(fixture.path(), data.path());
    daemon.ready();

    daemon.signal(Signal::TERM);

    assert!(daemon.still_running_after(Duration::from_millis(300)));
    daemon.ready();
}

#[test]
fn a_build_told_to_exit_on_start_exits_with_that_code_after_taking_the_lock() {
    let data = tempfile::tempdir().expect("tempdir");
    let dir = data.path().join("fixture");
    let fixture = fixture_build(&Build {
        exit_code_on_start: Some(8),
        ..Build::default()
    });

    let mut daemon = Daemon::spawn(fixture.path(), &dir);

    assert_eq!(daemon.exit().code(), Some(8));
    assert_eq!(mode(&dir), 0o700);
    assert!(dir.join("lock").exists());
    assert_eq!(read_store(&dir), None);
    assert!(!daemon.socket.exists());
}

#[test]
fn a_start_delay_holds_back_the_socket() {
    let data = tempfile::tempdir().expect("tempdir");
    let fixture = fixture_build(&Build {
        start_delay_ms: 500,
        ..Build::default()
    });
    let spawned = Instant::now();

    let mut daemon = Daemon::spawn(fixture.path(), data.path());
    daemon.ready();

    assert!(spawned.elapsed() >= Duration::from_millis(500));
}

/// Runs a daemon on `dir` that must refuse to start, and returns its exit code.
fn refused_start(binary: &Path, dir: &Path) -> Option<i32> {
    let mut daemon = Daemon::spawn(binary, dir);
    let code = daemon.exit().code();
    assert!(!daemon.socket.exists(), "a refused start left a socket");
    code
}

#[test]
fn a_missing_store_with_backups_present_needs_an_operator() {
    let data = tempfile::tempdir().expect("tempdir");
    write_backup(data.path(), 1, 1);

    assert_eq!(refused_start(FIXTURE.as_ref(), data.path()), Some(8));
    assert_eq!(read_store(data.path()), None);
}

#[test]
fn a_newer_store_needs_an_operator_and_stays_untouched() {
    let data = tempfile::tempdir().expect("tempdir");
    write_store(data.path(), 2);

    assert_eq!(refused_start(FIXTURE.as_ref(), data.path()), Some(8));
    assert_eq!(read_store(data.path()), Some(2));
    assert_eq!(read_backups(data.path()), []);
}

#[test]
fn a_damaged_store_needs_an_operator() {
    let data = tempfile::tempdir().expect("tempdir");
    fs::write(data.path().join("store"), "not a schema").expect("write");

    assert_eq!(refused_start(FIXTURE.as_ref(), data.path()), Some(8));
}

#[test]
fn an_older_store_is_backed_up_then_migrated() {
    let data = tempfile::tempdir().expect("tempdir");
    write_store(data.path(), 1);
    write_backup(data.path(), 4, 1);
    let fixture = fixture_build(&Build {
        schema: 3,
        ..Build::default()
    });

    Daemon::spawn(fixture.path(), data.path()).ready();

    assert_eq!(read_store(data.path()), Some(3));
    assert_eq!(read_backups(data.path()), [(4, 1), (5, 1)]);
}

#[test]
fn a_failing_migration_needs_an_operator_after_the_backup() {
    let data = tempfile::tempdir().expect("tempdir");
    write_store(data.path(), 1);
    let fixture = fixture_build(&Build {
        schema: 2,
        fail_migration: true,
        ..Build::default()
    });

    assert_eq!(refused_start(fixture.path(), data.path()), Some(8));
    assert_eq!(read_store(data.path()), Some(1));
    assert_eq!(read_backups(data.path()), [(1, 1)]);
}

fn restore(binary: &Path, dir: &Path) -> client::Restored {
    client::restore(binary, dir, TIMEOUT).expect("run contract restore")
}

/// Every file under `dir` and its contents.
fn tree(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut files = Vec::new();
    let mut pending = vec![dir.to_owned()];
    while let Some(next) = pending.pop() {
        for entry in fs::read_dir(&next).expect("read_dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                pending.push(path);
            } else {
                files.push((path.clone(), fs::read(&path).expect("read")));
            }
        }
    }
    files.sort();
    files
}

#[test]
fn restore_puts_back_the_newest_openable_backup_and_sets_the_newer_store_aside() {
    let data = tempfile::tempdir().expect("tempdir");
    write_store(data.path(), 5);
    write_backup(data.path(), 1, 1);
    write_backup(data.path(), 2, 2);
    write_backup(data.path(), 3, 4);
    let fixture = fixture_build(&Build {
        schema: 2,
        ..Build::default()
    });

    let restored = restore(fixture.path(), data.path());

    assert!(restored.exit.success(), "{restored:?}");
    assert_eq!(read_store(data.path()), Some(2));
    assert_eq!(read_backups(data.path()), [(1, 1), (2, 2), (3, 4)]);
    let set_aside: Vec<_> = tree(&data.path().join("set-aside"))
        .into_iter()
        .map(|(_, contents)| contents)
        .collect();
    assert_eq!(set_aside, [b"5".to_vec()]);
    assert!(restored.line.contains("restored backup 2"), "{restored:?}");
    Daemon::spawn(fixture.path(), data.path()).ready();
}

#[test]
fn restore_without_an_openable_backup_fails_and_changes_nothing() {
    let data = tempfile::tempdir().expect("tempdir");
    write_store(data.path(), 5);
    write_backup(data.path(), 1, 4);
    // The refused start leaves the lock file, which a restore may create.
    assert_eq!(refused_start(FIXTURE.as_ref(), data.path()), Some(8));
    let before = tree(data.path());

    let restored = restore(FIXTURE.as_ref(), data.path());

    assert_eq!(restored.exit.code, Some(1), "{restored:?}");
    assert!(!restored.line.is_empty());
    assert_eq!(tree(data.path()), before);
}

#[test]
fn restore_leaves_a_store_this_build_can_open_alone() {
    let data = tempfile::tempdir().expect("tempdir");
    write_store(data.path(), 1);
    write_backup(data.path(), 1, 1);
    let fixture = fixture_build(&Build {
        schema: 2,
        ..Build::default()
    });
    for schema in [1, 2] {
        write_store(data.path(), schema);

        let restored = restore(fixture.path(), data.path());

        assert!(restored.exit.success(), "{restored:?}");
        assert_eq!(read_store(data.path()), Some(schema));
        assert!(!data.path().join("set-aside").exists());
    }
}

#[test]
fn restore_fails_while_the_daemon_runs() {
    let data = tempfile::tempdir().expect("tempdir");
    let mut daemon = Daemon::spawn(FIXTURE.as_ref(), data.path());
    daemon.ready();

    let restored = restore(FIXTURE.as_ref(), data.path());

    assert_eq!(restored.exit.code, Some(1), "{restored:?}");
}
