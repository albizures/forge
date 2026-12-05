mod support;

use std::path::Path;
use std::time::Duration;

use forge_tool_contract::client::{self, RestoreError, Restored};

const TIMEOUT: Duration = Duration::from_secs(10);

fn restore(binary: &Path, dir: &Path, timeout: Duration) -> Result<Restored, RestoreError> {
    support::when_not_busy(
        || client::restore(binary, dir, timeout),
        |error| matches!(error, RestoreError::Spawn(e) if support::is_busy(e)),
    )
}

#[test]
fn restore_passes_the_directory_and_returns_the_exit_code_and_stdout_line() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::script(
        bin.path(),
        "fixture",
        r#"echo "got: $*"
echo 'no openable backup' >&2
exit 3"#,
    );
    let dir = bin.path().join("store dir");

    let restored = restore(&binary, &dir, TIMEOUT).expect("restore ran");

    assert_eq!(restored.status.code(), Some(3));
    assert!(!restored.status.success());
    assert_eq!(
        restored.line,
        format!("got: contract restore --dir {}", dir.display())
    );
    assert_eq!(restored.stderr_tail, "no openable backup");
}

#[test]
fn a_successful_restore_reports_success() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::script(bin.path(), "fixture", "echo 'nothing to restore'");

    let restored = restore(&binary, bin.path(), TIMEOUT).expect("restore ran");

    assert!(restored.status.success());
    assert_eq!(restored.line, "nothing to restore");
}

#[test]
fn a_restore_hanging_past_the_timeout_is_killed() {
    let bin = tempfile::tempdir().expect("tempdir");
    let pid_file = bin.path().join("pid");
    let binary = support::script(
        bin.path(),
        "fixture",
        &format!("echo $$ > '{}'\nexec sleep 60", pid_file.display()),
    );

    let error = restore(&binary, bin.path(), Duration::from_millis(300)).expect_err("hang");

    assert!(matches!(error, RestoreError::TimedOut(_)), "got {error:?}");
    support::assert_gone(&pid_file);
}
