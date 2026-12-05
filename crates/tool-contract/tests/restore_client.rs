mod support;

use std::time::Duration;

use forge_tool_contract::client::{self, RestoreError};

const TIMEOUT: Duration = Duration::from_secs(10);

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

    let restored = client::restore(&binary, &dir, TIMEOUT).expect("restore ran");

    assert_eq!(restored.exit.code, Some(3));
    assert!(!restored.exit.success());
    assert_eq!(
        restored.line,
        format!("got: contract restore --dir {}", dir.display())
    );
    assert_eq!(restored.exit.stderr_tail, "no openable backup");
}

#[test]
fn a_successful_restore_reports_success() {
    let bin = tempfile::tempdir().expect("tempdir");
    let binary = support::script(bin.path(), "fixture", "echo 'nothing to restore'");

    let restored = client::restore(&binary, bin.path(), TIMEOUT).expect("restore ran");

    assert!(restored.exit.success());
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

    let error = client::restore(&binary, bin.path(), Duration::from_millis(300)).expect_err("hang");

    assert!(matches!(error, RestoreError::TimedOut(_)), "got {error:?}");
    support::assert_gone(&pid_file);
}
