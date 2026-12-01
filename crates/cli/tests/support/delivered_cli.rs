//! Re-runs a test from a directory that holds the CLI the daemon delivers to Agents.
use std::process::Command;

/// Runs the named test again from a directory holding the CLI the daemon delivers to Agents.
/// Returns whether this process is that child.
pub fn is_child_with_delivered_cli(test: &str) -> bool {
    if std::env::var_os("FORGE_DELIVERED_CLI_CHILD").is_some() {
        return true;
    }
    let bin = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
    let child = bin.path().join("forge-server");
    // Same filesystem: a link is never open for writing, so it cannot be "Text file busy".
    std::fs::hard_link(std::env::current_exe().unwrap(), &child).unwrap();
    std::os::unix::fs::symlink(env!("CARGO_BIN_EXE_forge"), bin.path().join("forge")).unwrap();
    let output = Command::new(child)
        .args(["--exact", test, "--nocapture"])
        .env("FORGE_DELIVERED_CLI_CHILD", "1")
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    false
}
