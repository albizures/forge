//! Records the commit, because the version cannot tell two builds apart.
use std::{env, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed=FORGE_BROKER_BUILD_COMMIT");
    // HEAD changes on a checkout, and its log on every commit. A path that does not exist would
    // make Cargo rerun this script on every build.
    for name in ["HEAD", "logs/HEAD"] {
        if let Some(path) = git(&["rev-parse", "--git-path", name])
            && Path::new(&path).exists()
        {
            println!("cargo:rerun-if-changed={path}");
        }
    }
    println!("cargo:rerun-if-changed=build.rs");
    let commit = env::var("FORGE_BROKER_BUILD_COMMIT")
        .ok()
        .or_else(|| git(&["rev-parse", "HEAD"]))
        .filter(|commit| !commit.is_empty())
        .unwrap_or_else(|| "unknown".to_owned());
    println!("cargo:rustc-env=FORGE_BROKER_BUILD_COMMIT={commit}");
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_owned())
}
