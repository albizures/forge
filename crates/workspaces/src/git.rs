//! The daemon's only way to run git: explicit arguments, git's own text on failure, and nothing
//! from the environment that would point git at another repository.
use crate::failure::{Failure, Word};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

/// What git reads from the environment to pick a repository. A daemon started from a git hook
/// would otherwise run every command in the hook's repository.
const REPOSITORY_VARIABLES: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_COMMON_DIR",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_CEILING_DIRECTORIES",
    "GIT_DISCOVERY_ACROSS_FILESYSTEM",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
];

/// The git program the daemon runs.
#[derive(Clone, Debug)]
pub(crate) struct Git {
    program: PathBuf,
}

impl Default for Git {
    /// `git`, found on the daemon's `PATH`.
    fn default() -> Self {
        Self {
            program: PathBuf::from("git"),
        }
    }
}

/// How a git command ended.
pub(crate) enum Outcome {
    /// It succeeded, and printed this, trimmed.
    Succeeded(String),
    /// It failed, and said this on standard error, trimmed.
    Failed(String),
}

impl Git {
    /// Another program in git's place, such as a wrapper.
    pub(crate) fn new(program: PathBuf) -> Self {
        Self { program }
    }

    /// Runs git in a directory. `ceiling` stops git's search for a repository above it, so that
    /// only a repository at or below it is found.
    pub(crate) fn run(
        &self,
        directory: &Path,
        ceiling: Option<&Path>,
        args: &[&str],
    ) -> Result<Outcome, Failure> {
        let mut command = Command::new(&self.program);
        for name in REPOSITORY_VARIABLES {
            command.env_remove(name);
        }
        if let Some(ceiling) = ceiling {
            command.env("GIT_CEILING_DIRECTORIES", ceiling);
        }
        let output = command
            .arg("-C")
            .arg(directory)
            .args(args.iter().map(OsStr::new))
            // Its messages are shown to callers as they are, in one language.
            .env("LC_ALL", "C")
            .stdin(Stdio::null())
            .output()
            .map_err(|error| {
                Failure::new(
                    Word::Unknown,
                    format!(
                        "the daemon could not run {} ({error}).",
                        self.program.display()
                    ),
                )
            })?;
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
        Ok(if output.status.success() {
            Outcome::Succeeded(text(&output.stdout))
        } else {
            Outcome::Failed(text(&output.stderr))
        })
    }
}
