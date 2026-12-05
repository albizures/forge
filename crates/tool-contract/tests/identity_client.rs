mod support;

use std::time::Duration;

use forge_tool_contract::Identity;
use forge_tool_contract::client::{self, IdentityError};

const TIMEOUT: Duration = Duration::from_secs(10);

fn identity(binary: &std::path::Path, timeout: Duration) -> Result<Identity, IdentityError> {
    support::when_not_busy(
        || client::identity(binary, timeout),
        |error| matches!(error, IdentityError::Spawn(e) if support::is_busy(e)),
    )
}

#[test]
fn good_output_parses_into_an_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let binary = support::script(
        dir.path(),
        "fixture",
        r#"[ "$1 $2" = "contract identity" ] || exit 3
echo '{"name":"fixture","version":"1.2.3","commit":"0123456789abcdef0123456789abcdef01234567","dirty":true,"contract":1,"extra":"x"}'"#,
    );

    let found = identity(&binary, TIMEOUT).expect("identity");

    assert_eq!(
        found,
        Identity {
            name: "fixture".to_owned(),
            version: "1.2.3".to_owned(),
            commit: "0123456789abcdef0123456789abcdef01234567".to_owned(),
            dirty: true,
            contract: 1,
        }
    );
}

#[test]
fn output_that_is_not_an_identity_is_reported() {
    let dir = tempfile::tempdir().expect("tempdir");
    let binary = support::script(dir.path(), "fixture", r#"echo '{"name":"fixture"'"#);

    let error = identity(&binary, TIMEOUT).expect_err("bad JSON");

    let IdentityError::Json { stdout, .. } = error else {
        panic!("expected a JSON error, got {error:?}");
    };
    assert_eq!(stdout, "{\"name\":\"fixture\"\n");
}

#[test]
fn a_nonzero_exit_is_reported_with_its_code_and_stderr() {
    let dir = tempfile::tempdir().expect("tempdir");
    let binary = support::script(dir.path(), "fixture", "echo 'no such command' >&2\nexit 2");

    let error = identity(&binary, TIMEOUT).expect_err("nonzero exit");

    let IdentityError::Failed(exit) = error else {
        panic!("expected a failed exit, got {error:?}");
    };
    assert_eq!(exit.code, Some(2));
    assert_eq!(exit.stderr_tail, "no such command");
}

#[test]
fn a_hang_past_the_timeout_is_reported_and_the_child_killed() {
    let dir = tempfile::tempdir().expect("tempdir");
    let pid_file = dir.path().join("pid");
    let binary = support::script(
        dir.path(),
        "fixture",
        &format!("echo $$ > '{}'\nexec sleep 60", pid_file.display()),
    );
    let started = std::time::Instant::now();

    let error = identity(&binary, Duration::from_millis(300)).expect_err("hang");

    assert!(
        matches!(error, IdentityError::TimedOut(timeout) if timeout == Duration::from_millis(300)),
        "expected a timeout, got {error:?}"
    );
    assert!(
        started.elapsed() < Duration::from_secs(5),
        "the client waited too long"
    );
    support::assert_gone(&pid_file);
}

#[test]
fn an_identity_of_another_contract_version_is_refused_with_its_version() {
    let dir = tempfile::tempdir().expect("tempdir");
    // A future contract version may change every field but `name` and `contract`.
    let binary = support::script(
        dir.path(),
        "fixture",
        r#"echo '{"name":"fixture","version":3,"contract":2}'"#,
    );

    let error = identity(&binary, TIMEOUT).expect_err("contract 2");

    assert!(
        matches!(error, IdentityError::UnsupportedContract { found: 2 }),
        "got {error:?}"
    );
}

#[test]
fn identity_output_keeps_the_exact_text_printed_beside_the_identity() {
    let dir = tempfile::tempdir().expect("tempdir");
    let printed = r#"{"name":"fixture","version":"1.2.3","commit":"0123456789abcdef0123456789abcdef01234567","dirty":false,"contract":1,"extra":"x"}"#;
    let binary = support::script(dir.path(), "fixture", &format!("echo '{printed}'"));

    let output = support::when_not_busy(
        || client::identity_output(&binary, TIMEOUT),
        |error| matches!(error, IdentityError::Spawn(e) if support::is_busy(e)),
    )
    .expect("identity");

    assert_eq!(output.stdout, format!("{printed}\n"));
    assert_eq!(output.identity.name, "fixture");
}
