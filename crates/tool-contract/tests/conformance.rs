//! The conformance helper, run against stand-in Tool binaries.

#![cfg(feature = "conformance")]

mod support;

use std::fs;
use std::path::Path;

use forge_tool_contract::client::Exit;
use forge_tool_contract::conformance::{Conformance, Evidence, Failure, Rule, Scenarios, Store};

const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";

fn identity_json(name: &str, contract: u32) -> String {
    format!(
        r#"{{"name":"{name}","version":"1.2.3","commit":"{COMMIT}","dirty":false,"contract":{contract}}}"#
    )
}

#[test]
fn an_identity_naming_another_tool_breaks_the_name_rule() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::script(
        bin.path(),
        "fixture",
        &format!("echo '{}'", identity_json("other", 1)),
    );
    support::ready(&binary);

    let failure = Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("name mismatch");

    assert_eq!(failure.rule, Rule::IdentityName);
    assert_eq!(
        failure.evidence,
        Evidence::Mismatch {
            expected: "forge-other".to_owned(),
            found: "forge-fixture".to_owned(),
        }
    );
}

#[test]
fn an_identity_of_another_contract_version_breaks_the_contract_rule() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::script(
        bin.path(),
        "fixture",
        &format!("echo '{}'", identity_json("fixture", 2)),
    );
    support::ready(&binary);

    let failure = Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("contract 2");

    assert_eq!(failure.rule, Rule::IdentityContract);
    assert_eq!(
        failure.evidence,
        Evidence::Mismatch {
            expected: "1".to_owned(),
            found: "2".to_owned(),
        }
    );
}

#[test]
fn an_identity_of_a_future_contract_with_other_fields_changed_breaks_the_contract_rule() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::script(
        bin.path(),
        "fixture",
        r#"echo '{"name":"fixture","version":3,"contract":2}'"#,
    );
    support::ready(&binary);

    let failure = Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("contract 2");

    assert_eq!(failure.rule, Rule::IdentityContract);
    assert_eq!(
        failure.evidence,
        Evidence::Mismatch {
            expected: "1".to_owned(),
            found: "2".to_owned(),
        }
    );
}

#[test]
fn identity_output_that_changes_between_runs_breaks_the_stability_rule() {
    let bin = tempfile::tempdir().expect("tempdir");
    let counter = bin.path().join("runs");
    let binary = support::script(
        bin.path(),
        "fixture",
        &format!(
            r#"echo x >> '{counter}'
runs=$(wc -l < '{counter}')
echo '{{"name":"fixture","version":"1.2.3","commit":"{COMMIT}","dirty":false,"contract":1,"run":'$runs'}}'"#,
            counter = counter.display()
        ),
    );
    support::ready(&binary);

    let failure = Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("unstable");

    assert_eq!(failure.rule, Rule::IdentityIsStable);
    let Evidence::Mismatch { expected, found } = failure.evidence else {
        panic!("expected a mismatch, got {:?}", failure.evidence);
    };
    assert_ne!(expected, found);
    assert!(expected.contains(r#""run":"#), "got {expected:?}");
}

#[test]
fn identity_output_that_is_not_json_breaks_the_json_rule() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::script(bin.path(), "fixture", "echo 'not json'");
    support::ready(&binary);

    let failure = Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("not json");

    assert_eq!(failure.rule, Rule::IdentityIsJson);
    assert!(
        matches!(&failure.evidence, Evidence::Other(text) if text.contains("not json")),
        "got {failure}"
    );
}

#[test]
fn an_identity_command_that_fails_reports_its_exit_code_and_stderr() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::script(bin.path(), "fixture", "echo 'no such command' >&2\nexit 2");
    support::ready(&binary);

    let failure = Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("exit 2");

    assert_eq!(failure.rule, Rule::IdentityIsJson);
    assert_eq!(
        failure.evidence,
        Evidence::Exit(forge_tool_contract::client::Exit {
            code: Some(2),
            stderr_tail: "no such command".to_owned(),
        })
    );
}

/// A stand-in whose identity is right and whose `contract restore` runs `restore`, with the
/// directory in `$4`.
fn restoring(bin: &std::path::Path, restore: &str) -> std::path::PathBuf {
    let binary = support::script(
        bin,
        "fixture",
        &format!(
            r#"case "$1 $2" in
"contract identity") echo '{}' ;;
"contract restore") {restore} ;;
*) echo "unexpected: $*" >&2; exit 64 ;;
esac"#,
            identity_json("fixture", 1)
        ),
    );
    support::ready(&binary);
    binary
}

#[test]
fn a_restore_that_fails_on_a_missing_directory_breaks_the_no_op_rule() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = restoring(bin.path(), "echo 'no store' >&2; exit 3");

    let failure = Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("restore fails");

    assert_eq!(failure.rule, Rule::RestoreMissingDirIsNoOp);
    assert_eq!(
        failure.evidence,
        Evidence::Exit(forge_tool_contract::client::Exit {
            code: Some(3),
            stderr_tail: "no store".to_owned(),
        })
    );
}

#[test]
fn a_restore_that_creates_a_missing_directory_breaks_the_no_op_rule() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = restoring(bin.path(), r#"mkdir -p "$4"; echo 'nothing to restore'"#);

    let failure = Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("restore creates");

    assert_eq!(failure.rule, Rule::RestoreMissingDirIsNoOp);
    assert_eq!(
        failure.evidence,
        Evidence::Mismatch {
            expected: "no directory".to_owned(),
            found: "a directory".to_owned(),
        }
    );
}

/// Runs the helper against a stand-in with `flaws`, and returns its failure.
fn failure_with(flaws: &[&str]) -> forge_tool_contract::conformance::Failure {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::standin(bin.path(), "fixture", flaws);
    Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("a broken rule")
}

#[test]
fn a_socket_readable_by_others_breaks_the_socket_mode_rule() {
    let failure = failure_with(&["socket-mode"]);

    assert_eq!(failure.rule, Rule::SocketMode);
    let Evidence::Mode { path, found } = failure.evidence else {
        panic!("expected a mode, got {failure}");
    };
    assert!(path.ends_with("fixture.sock"), "got {}", path.display());
    assert_eq!(found, 0o644);
}

#[test]
fn a_daemon_that_exits_at_start_breaks_the_start_rule_with_its_exit() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = restoring(bin.path(), "echo 'nothing to restore'");

    let failure = Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("no daemon");

    assert_eq!(failure.rule, Rule::DaemonAnswers);
    let Evidence::Exit(exit) = failure.evidence else {
        panic!("expected an exit, got {failure}");
    };
    assert_eq!(exit.code, Some(64));
    assert!(
        exit.stderr_tail
            .starts_with("unexpected: daemon run --dir ")
    );
}

#[test]
fn a_directory_open_to_others_breaks_the_directory_mode_rule() {
    let failure = failure_with(&["dir-mode"]);

    assert_eq!(failure.rule, Rule::DirectoryMode);
    assert!(
        matches!(failure.evidence, Evidence::Mode { found: 0o755, .. }),
        "got {failure}"
    );
}

#[test]
fn a_status_answer_with_another_identity_breaks_the_status_identity_rule() {
    let failure = failure_with(&["status-identity"]);

    assert_eq!(failure.rule, Rule::StatusIdentity);
    let Evidence::Mismatch { expected, found } = failure.evidence else {
        panic!("expected a mismatch, got {failure}");
    };
    assert!(expected.contains(r#""version":"1.2.3""#), "got {expected}");
    assert!(found.contains(r#""version":"9.9.9""#), "got {found}");
}

#[test]
fn a_started_time_before_the_start_breaks_the_started_rule() {
    let failure = failure_with(&["started-early"]);

    assert_eq!(failure.rule, Rule::StatusStarted);
}

#[test]
fn a_second_daemon_exiting_8_breaks_the_lock_rule() {
    let failure = failure_with(&["second-exits-8"]);

    assert_eq!(failure.rule, Rule::SecondDaemonFails);
    assert_eq!(
        failure.evidence,
        Evidence::Exit(forge_tool_contract::client::Exit {
            code: Some(8),
            stderr_tail: "refusing a store in use".to_owned(),
        })
    );
}

#[test]
fn a_restore_that_ignores_a_running_daemon_breaks_the_restore_lock_rule() {
    let failure = failure_with(&["restore-ignores-lock"]);

    assert_eq!(failure.rule, Rule::RestoreFailsWhileDaemonRuns);
    assert!(
        matches!(&failure.evidence, Evidence::Exit(exit) if exit.code == Some(0)),
        "got {failure}"
    );
}

#[test]
fn a_stop_on_sigterm_with_another_code_breaks_the_stop_rule() {
    let failure = failure_with(&["term-exits-3"]);

    assert_eq!(failure.rule, Rule::StopOnSigterm);
    assert!(
        matches!(&failure.evidence, Evidence::Exit(exit) if exit.code == Some(3)),
        "got {failure}"
    );
}

#[test]
fn a_socket_left_after_the_stop_breaks_the_socket_removal_rule() {
    let failure = failure_with(&["leave-socket"]);

    assert_eq!(failure.rule, Rule::StopRemovesSocket);
    assert!(
        matches!(&failure.evidence, Evidence::Other(text) if text.contains("fixture.sock")),
        "got {failure}"
    );
}

#[test]
fn a_daemon_that_cannot_start_again_after_a_stop_breaks_the_lock_release_rule() {
    let failure = failure_with(&["no-restart"]);

    assert_eq!(failure.rule, Rule::StopReleasesLock);
    assert_eq!(
        failure.evidence,
        Evidence::Exit(forge_tool_contract::client::Exit {
            code: Some(1),
            stderr_tail: "the directory is still locked".to_owned(),
        })
    );
}

#[test]
fn a_daemon_that_cannot_bind_over_a_stale_socket_breaks_the_stale_socket_rule() {
    let failure = failure_with(&["keep-stale"]);

    assert_eq!(failure.rule, Rule::StaleSocketReplaced);
    let Evidence::Exit(exit) = failure.evidence else {
        panic!("expected an exit, got {failure}");
    };
    assert_eq!(exit.code, Some(1));
    assert!(
        exit.stderr_tail.contains("Address already in use"),
        "got {}",
        exit.stderr_tail
    );
}

#[test]
fn an_over_long_directory_exiting_8_breaks_the_long_path_rule() {
    let failure = failure_with(&["long-exits-8"]);

    assert_eq!(failure.rule, Rule::LongSocketPathFails);
    let Evidence::Exit(exit) = failure.evidence else {
        panic!("expected an exit, got {failure}");
    };
    assert_eq!(exit.code, Some(8));
    // The socket path the helper chose is one byte over the limit.
    let path = exit
        .stderr_tail
        .strip_prefix("socket path too long: ")
        .expect("the stand-in names the path");
    assert_eq!(path.len(), 108);
}

#[test]
fn a_failed_check_leaves_no_daemon_running() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::standin(bin.path(), "fixture", &["socket-mode"]);

    Conformance::new(&binary, Store::Without)
        .run()
        .expect_err("socket mode");

    let pids = std::fs::read_to_string(bin.path().join("pids")).expect("a daemon ran");
    assert_eq!(pids.lines().count(), 1);
    for pid in pids.lines() {
        assert!(
            !std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "daemon {pid} is still there"
        );
    }
}

#[test]
fn a_tool_that_follows_every_generic_rule_passes_and_is_left_stopped() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::standin(bin.path(), "fixture", &[]);

    Conformance::new(&binary, Store::Without)
        .run()
        .expect("conforms");

    let pids = std::fs::read_to_string(bin.path().join("pids")).expect("daemons ran");
    for pid in pids.lines() {
        assert!(
            !std::path::Path::new(&format!("/proc/{pid}")).exists(),
            "daemon {pid} is still there"
        );
    }
}

#[test]
fn a_restore_that_creates_its_lock_file_in_an_empty_directory_passes() {
    // The stand-in's restore takes its directory lock, which creates the lock file, in the empty
    // directory and in the stopped daemon's directory alike.
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::standin(bin.path(), "fixture", &[]);

    Conformance::new(&binary, Store::Without)
        .run()
        .expect("taking the lock is allowed");
}

#[test]
fn a_restore_that_deletes_an_existing_entry_breaks_the_after_stop_rule() {
    let failure = failure_with(&["restore-deletes"]);

    assert_eq!(failure.rule, Rule::RestoreAfterStopIsNoOp);
    assert_eq!(
        failure.evidence,
        Evidence::Changed {
            added: vec![],
            removed: vec!["stopped".into()],
            modified: vec![],
        }
    );
}

#[test]
fn a_restore_after_which_the_daemon_cannot_start_breaks_the_empty_dir_rule() {
    let failure = failure_with(&["restore-blocks-start"]);

    assert_eq!(failure.rule, Rule::RestoreEmptyDirIsNoOp);
    assert_eq!(
        failure.evidence,
        Evidence::Exit(Exit {
            code: Some(1),
            stderr_tail: "a restore left the directory blocked".to_owned(),
        })
    );
}

/// The stand-in's toy store: `store` holds its version (the stand-in opens 1, and its migration
/// from 0 fails), and `backups/<n>` hold older stores.
struct ToyStore {
    failing_migration: bool,
}

impl Scenarios for ToyStore {
    fn newer_store(&self, dir: &Path) {
        fs::write(dir.join("store"), "2").expect("write store");
    }

    fn newer_store_with_backup(&self, dir: &Path) {
        self.newer_store(dir);
        fs::create_dir(dir.join("backups")).expect("mkdir backups");
        fs::write(dir.join("backups/1"), "1").expect("write backup");
        fs::write(dir.join("backups/2"), "2").expect("write backup");
    }

    fn failing_migration(&self, dir: &Path) -> bool {
        if self.failing_migration {
            fs::write(dir.join("store"), "0").expect("write store");
        }
        self.failing_migration
    }
}

const ALL_SCENARIOS: ToyStore = ToyStore {
    failing_migration: true,
};

/// Runs the helper against a stand-in with a toy store and `flaws`.
fn run_with_store(scenarios: &ToyStore, flaws: &[&str]) -> Result<(), Failure> {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::standin_with_store(bin.path(), "fixture", flaws);
    let result = Conformance::new(&binary, Store::With(scenarios)).run();
    assert_no_daemon_left(bin.path());
    result
}

fn store_failure(flaws: &[&str]) -> Failure {
    run_with_store(&ALL_SCENARIOS, flaws).expect_err("a broken rule")
}

fn assert_no_daemon_left(bin: &Path) {
    let pids = fs::read_to_string(bin.join("pids")).unwrap_or_default();
    for pid in pids.lines() {
        assert!(
            !Path::new(&format!("/proc/{pid}")).exists(),
            "daemon {pid} is still there"
        );
    }
}

#[test]
fn a_tool_whose_store_follows_every_rule_passes() {
    run_with_store(&ALL_SCENARIOS, &[]).expect("conforms");
}

#[test]
fn a_newer_store_exiting_1_breaks_the_needs_operator_rule() {
    let failure = store_failure(&["newer-exits-1"]);

    assert_eq!(failure.rule, Rule::NewerStoreNeedsOperator);
    assert_eq!(
        failure.evidence,
        Evidence::Exit(Exit {
            code: Some(1),
            stderr_tail: "the store is newer than this build".to_owned(),
        })
    );
}

#[test]
fn a_failing_migration_that_binds_first_breaks_the_needs_operator_rule() {
    let failure = store_failure(&["migration-binds-first"]);

    assert_eq!(failure.rule, Rule::FailingMigrationNeedsOperator);
    assert!(
        matches!(&failure.evidence, Evidence::Other(text) if text.contains("fixture.sock")),
        "got {failure}"
    );
}

#[test]
fn without_a_failing_migration_scenario_the_migration_check_is_skipped() {
    let scenarios = ToyStore {
        failing_migration: false,
    };

    run_with_store(&scenarios, &["migration-binds-first"]).expect("not checked");
}

#[test]
fn a_restore_that_ignores_an_openable_backup_breaks_the_restore_rule() {
    let failure = store_failure(&["restore-ignores-backup"]);

    assert_eq!(failure.rule, Rule::RestoreNewerWithBackup);
    assert!(
        matches!(&failure.evidence, Evidence::Exit(exit) if exit.code == Some(1)),
        "got {failure}"
    );
}

#[test]
fn a_restore_that_leaves_the_newer_store_breaks_the_restored_store_rule() {
    let failure = store_failure(&["restore-keeps-store"]);

    assert_eq!(failure.rule, Rule::RestoredStoreAnswers);
    assert_eq!(
        failure.evidence,
        Evidence::Exit(Exit {
            code: Some(8),
            stderr_tail: "the store is newer than this build".to_owned(),
        })
    );
}

#[test]
fn a_restore_without_a_backup_exiting_0_breaks_the_fails_rule() {
    let failure = store_failure(&["no-backup-exits-0"]);

    assert_eq!(failure.rule, Rule::RestoreNewerWithoutBackupFails);
    assert!(
        matches!(&failure.evidence, Evidence::Exit(exit) if exit.code == Some(0)),
        "got {failure}"
    );
}

#[test]
fn a_restore_without_a_backup_that_rewrites_the_store_breaks_the_unchanged_rule() {
    let failure = store_failure(&["no-backup-downgrades"]);

    assert_eq!(failure.rule, Rule::RestoreNewerWithoutBackupChangesNothing);
    assert_eq!(
        failure.evidence,
        Evidence::Changed {
            added: vec![],
            removed: vec![],
            modified: vec!["store".into()],
        }
    );
}

#[test]
fn a_restore_without_a_backup_that_sets_the_store_aside_breaks_the_unchanged_rule() {
    let failure = store_failure(&["no-backup-sets-aside"]);

    assert_eq!(failure.rule, Rule::RestoreNewerWithoutBackupChangesNothing);
    assert_eq!(
        failure.evidence,
        Evidence::Changed {
            added: vec!["set-aside".into(), "set-aside/store".into()],
            removed: vec!["store".into()],
            modified: vec![],
        }
    );
}
