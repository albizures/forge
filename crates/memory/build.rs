//! Records the commit, because the version cannot tell two builds apart, and whether the checkout
//! had uncommitted changes, because the commit cannot tell those apart either.
#[path = "build/identity.rs"]
mod identity;

use std::{env, path::Path, process::Command};

fn main() {
    println!("cargo:rerun-if-env-changed={}", identity::COMMIT);
    println!("cargo:rerun-if-env-changed={}", identity::DIRTY);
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
    let (commit, dirty) =
        identity::choose(|name| env::var(name).ok(), git).unwrap_or_else(|error| panic!("{error}"));
    println!("cargo:rustc-env={}={commit}", identity::COMMIT);
    println!("cargo:rustc-env={}={dirty}", identity::DIRTY);
}

fn git(arguments: &[&str]) -> Option<String> {
    let output = Command::new("git").args(arguments).output().ok()?;
    let text = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| text.trim().to_owned())
}
