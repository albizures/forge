//! The command entry point: arguments and an explicit environment in, an exit code out.
use forgeup::{Environment, Timing, run, service::fake::FakeServiceManager};
use std::{process::Command, time::Duration};

fn forgeup(args: &[&str]) -> (i32, String, String) {
    let (mut stdout, mut stderr) = (Vec::new(), Vec::new());
    let code = run(
        std::iter::once("forgeup").chain(args.iter().copied()),
        &Environment::default(),
        &FakeServiceManager::new(),
        &Timing::default(),
        &mut stdout,
        &mut stderr,
    );
    (
        code,
        String::from_utf8(stdout).unwrap(),
        String::from_utf8(stderr).unwrap(),
    )
}

#[test]
fn help_succeeds_on_stdout() {
    let (code, stdout, stderr) = forgeup(&["--help"]);
    assert_eq!(code, 0, "{stderr}");
    assert!(stdout.contains("Usage: forgeup"), "{stdout}");
    assert_eq!(stderr, "");
}

#[test]
fn an_unknown_command_is_a_usage_error_on_stderr() {
    let (code, stdout, stderr) = forgeup(&["frobnicate"]);
    assert_eq!(code, 2);
    assert_eq!(stdout, "");
    assert!(stderr.contains("frobnicate"), "{stderr}");
}

#[test]
fn production_timing_defaults() {
    assert_eq!(
        Timing::default(),
        Timing {
            readiness_deadline: Duration::from_secs(120),
            poll_interval: Duration::from_millis(200),
            status_timeout: Duration::from_secs(2),
            identity_timeout: Duration::from_secs(5),
        }
    );
}

#[test]
fn the_binary_exits_with_the_entry_points_codes() {
    let binary = env!("CARGO_BIN_EXE_forgeup");
    let help = Command::new(binary).arg("--help").output().unwrap();
    assert_eq!(help.status.code(), Some(0), "{help:?}");
    assert!(
        String::from_utf8(help.stdout)
            .unwrap()
            .contains("Usage: forgeup")
    );
    let unknown = Command::new(binary).arg("frobnicate").output().unwrap();
    assert_eq!(unknown.status.code(), Some(2), "{unknown:?}");
}
