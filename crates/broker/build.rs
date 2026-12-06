//! Records the commit, because the version cannot tell two builds apart, and whether the checkout
//! had uncommitted changes, because the commit cannot tell those apart either.
use std::{env, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed=FORGE_BROKER_BUILD_COMMIT");
    println!("cargo:rerun-if-env-changed=FORGE_BROKER_BUILD_DIRTY");
    // HEAD changes on a checkout, its log on every commit, and the index when changes are staged.
    // A path that does not exist would make Cargo rerun this script on every build.
    for name in ["HEAD", "logs/HEAD", "index"] {
        if let Some(path) = git(&["rev-parse", "--git-path", name])
            && Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    // The crate's own files, so that editing one marks the build dirty.
    println!("cargo:rerun-if-changed=.");
    let commit = env::var("FORGE_BROKER_BUILD_COMMIT")
        .ok()
        .or_else(|| git(&["rev-parse", "HEAD"]))
        .filter(|commit| !commit.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    // The same rule as Forge's own build: dirty when `git status --porcelain` lists anything.
    let dirty = env::var("FORGE_BROKER_BUILD_DIRTY").unwrap_or_else(|_| {
        git(&["status", "--porcelain"])
            .is_some_and(|status| !status.is_empty())
            .to_string()
    });
    assert!(
        matches!(dirty.as_str(), "true" | "false"),
        "FORGE_BROKER_BUILD_DIRTY must be `true` or `false`"
    );
    println!("cargo:rustc-env=FORGE_BROKER_BUILD_COMMIT={commit}");
    println!("cargo:rustc-env=FORGE_BROKER_BUILD_DIRTY={dirty}");
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_owned())
}
