//! Real git repositories in the temporary Workspace Roots, made by the test process's own git.

use super::World;
use std::{
    path::{Path, PathBuf},
    process::Command,
};

/// What git reads from the environment to pick a repository, which would send these commands to
/// another one when the tests run inside a git hook.
const REPOSITORY_VARIABLES: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CEILING_DIRECTORIES",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
];

/// Runs git in a directory, asserts success, and returns its trimmed standard output.
#[track_caller]
pub fn git(directory: &Path, args: &[&str]) -> String {
    let mut command = Command::new("git");
    for name in REPOSITORY_VARIABLES {
        command.env_remove(name);
    }
    let output = command
        .args(["-c", "user.name=Test", "-c", "user.email=test@example.com"])
        .args([
            "-c",
            "init.defaultBranch=main",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(directory)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?} in {}: {}",
        directory.display(),
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// A new repository with one commit at this path, made with its parents, by its real path.
pub fn repository(path: &Path) -> PathBuf {
    std::fs::create_dir_all(path).unwrap();
    git(path, &["init", "-q"]);
    git(path, &["commit", "-q", "--allow-empty", "-m", "first"]);
    path.canonicalize().unwrap()
}

impl World {
    /// A Workspace Root registered as this Workspace Id.
    pub fn workspace(&self, id: &str) -> PathBuf {
        let root = self.new_root(id);
        self.person()
            .run(&["workspace", "add", id, super::arg(&root)])
            .ok();
        root
    }

    /// A local bare repository outside every Workspace Root, added to a repository as its
    /// `origin` with the current branch pushed, so that remote-tracking branches exist without a
    /// network. Returns the bare repository's path.
    pub fn remote(&self, repository: &Path) -> PathBuf {
        let remotes = self.root().join("remotes");
        std::fs::create_dir_all(&remotes).unwrap();
        let bare = tempfile::Builder::new()
            .suffix(".git")
            .tempdir_in(&remotes)
            .unwrap()
            .keep();
        git(&bare, &["init", "-q", "--bare"]);
        git(
            repository,
            &["remote", "add", "origin", bare.to_str().unwrap()],
        );
        git(repository, &["push", "-q", "-u", "origin", "HEAD"]);
        bare
    }
}

/// The branch checked out in a worktree.
pub fn branch(worktree: &Path) -> String {
    git(worktree, &["symbolic-ref", "--short", "HEAD"])
}
