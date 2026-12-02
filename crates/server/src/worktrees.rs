//! Git and platform-shell operations for Managed Worktrees. Everything here is local:
//! no `git fetch`, no `gh`, no network.
use forge_app::{
    CHECKOUT_MISSING, GIT_METADATA_INVALID, ManagedWorktreeAdapter, RegistrationError,
    WorktreeSafetyAssessment,
};
use std::{
    fs,
    path::Path,
    process::{Command, Output},
};

/// How much of a failed hook's output its error carries.
const HOOK_OUTPUT_TAIL_LINES: usize = 20;

/// Server-only adapter for Git worktree lifecycle and platform-shell setup hooks.
pub struct GitWorktreeAdapter;

/// Runs Git in `folder`; a failure carries Git's own text.
fn git(folder: &Path, arguments: &[&str]) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(folder)
        .args(arguments)
        .output()
        .map_err(|error| format!("could not run git: {error}"))?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    } else {
        Err(String::from_utf8_lossy(&output.stderr).trim().to_owned())
    }
}

fn git_failed(code: &'static str, what: &str, text: &str) -> RegistrationError {
    RegistrationError::new(code, format!("{what}; git said: {text}"))
}

/// How Git registers `path` among the worktrees of `repository`.
#[derive(Clone, Copy, Eq, PartialEq)]
enum Registration {
    Unregistered,
    Registered,
    Locked,
}

fn registration(repository: &Path, path: &Path) -> Result<Registration, RegistrationError> {
    let list = git(repository, &["worktree", "list", "--porcelain"])
        .map_err(|text| git_failed("managed-worktree-invalid", "cannot list worktrees", &text))?;
    let wanted = format!("worktree {}", path.to_string_lossy());
    let Some(entry) = list
        .split("\n\n")
        .find(|entry| entry.lines().next() == Some(wanted.as_str()))
    else {
        return Ok(Registration::Unregistered);
    };
    if entry
        .lines()
        .any(|line| line == "locked" || line.starts_with("locked "))
    {
        Ok(Registration::Locked)
    } else {
        Ok(Registration::Registered)
    }
}

fn locked_error(path: &Path) -> RegistrationError {
    RegistrationError::new(
        "managed-worktree-locked",
        format!(
            "the worktree at `{}` is locked; Forge never removes a locked worktree (unlock it with `git worktree unlock`)",
            path.display()
        ),
    )
}

/// Drops Git's registration of a worktree whose directory is gone.
fn unregister_missing(repository: &Path, path: &Path) -> Result<(), RegistrationError> {
    git(
        repository,
        &["worktree", "remove", "--force", &path.to_string_lossy()],
    )
    .map(|_| ())
    .map_err(|text| {
        git_failed(
            "managed-worktree-remove-failed",
            "could not clear the stale worktree registration",
            &text,
        )
    })
}

fn delete_raw(path: &Path) -> Result<(), RegistrationError> {
    fs::remove_dir_all(path).map_err(|error| {
        RegistrationError::new(
            "managed-worktree-remove-failed",
            format!("could not delete `{}`: {error}", path.display()),
        )
    })
}

/// Whether anything exists at `path`. Only `NotFound` means absent.
fn exists(path: &Path) -> Result<bool, RegistrationError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(RegistrationError::new(
            "managed-worktree-unreadable",
            format!("cannot inspect `{}`: {error}", path.display()),
        )),
    }
}

/// The last lines of a hook's standard output and error.
fn tail(output: &Output) -> String {
    let text = [&output.stdout[..], &output.stderr[..]]
        .map(String::from_utf8_lossy)
        .join("");
    let lines: Vec<_> = text.trim_end().lines().collect();
    lines[lines.len().saturating_sub(HOOK_OUTPUT_TAIL_LINES)..].join("\n")
}

impl ManagedWorktreeAdapter for GitWorktreeAdapter {
    fn branch_exists(&self, repository: &Path, branch: &str) -> Result<bool, RegistrationError> {
        git(repository, &["check-ref-format", "--branch", branch]).map_err(|text| {
            git_failed(
                "invalid-branch",
                &format!("`{branch}` is not a valid branch name"),
                &text,
            )
        })?;
        Ok(git(
            repository,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("refs/heads/{branch}"),
            ],
        )
        .is_ok())
    }

    fn create(
        &self,
        repository: &Path,
        path: &Path,
        branch: &str,
        base: Option<&str>,
    ) -> Result<(), RegistrationError> {
        let path = path.to_string_lossy();
        let arguments = match base {
            Some(base) => vec!["worktree", "add", "-b", branch, &path, base],
            None => vec!["worktree", "add", &path, branch],
        };
        git(repository, &arguments).map(|_| ()).map_err(|text| {
            git_failed(
                "managed-worktree-create-failed",
                "could not create the Managed Worktree",
                &text,
            )
        })
    }

    fn clear_leftover(&self, repository: &Path, path: &Path) -> Result<(), RegistrationError> {
        let registered = registration(repository, path)?;
        if registered == Registration::Locked {
            return Err(locked_error(path));
        }
        if exists(path)? {
            delete_raw(path)?;
        }
        if registered == Registration::Registered {
            unregister_missing(repository, path)?;
        }
        Ok(())
    }

    fn validate_recovery(&self, repository: &Path, path: &Path) -> Result<(), RegistrationError> {
        let invalid = |why: &str| {
            RegistrationError::new(
                "worktree-recovery-invalid",
                format!(
                    "`{}` is not a checkout of the Project's repository: {why}",
                    path.display()
                ),
            )
        };
        let actual = fs::canonicalize(path).map_err(|_| invalid("it does not exist"))?;
        let root = git(path, &["rev-parse", "--show-toplevel"]).map_err(|text| invalid(&text))?;
        if fs::canonicalize(root).ok() != Some(actual) {
            return Err(invalid("it is inside another checkout"));
        }
        let common = |folder: &Path| {
            git(
                folder,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .ok()
            .and_then(|dir| fs::canonicalize(dir).ok())
        };
        match (common(repository), common(path)) {
            (Some(expected), Some(found)) if expected == found => Ok(()),
            _ => Err(invalid("it belongs to another repository")),
        }
    }

    fn remove(&self, repository: &Path, path: &Path, force: bool) -> Result<(), RegistrationError> {
        let registered = registration(repository, path)?;
        if !exists(path)? {
            if registered == Registration::Registered {
                unregister_missing(repository, path)?;
            }
            return Ok(());
        }
        if registered == Registration::Locked {
            return Err(locked_error(path));
        }
        let text = path.to_string_lossy();
        let mut arguments = vec!["worktree", "remove"];
        if force {
            arguments.push("--force");
        }
        arguments.push(&text);
        let Err(said) = git(repository, &arguments) else {
            return Ok(());
        };
        if force
            && self
                .assess(path)
                .facts
                .iter()
                .any(|fact| fact == GIT_METADATA_INVALID)
        {
            delete_raw(path)?;
            if registered == Registration::Registered {
                unregister_missing(repository, path)?;
            }
            return Ok(());
        }
        Err(git_failed(
            "managed-worktree-remove-failed",
            "could not remove the Managed Worktree",
            &said,
        ))
    }

    fn assess(&self, path: &Path) -> WorktreeSafetyAssessment {
        let only = |fact: &str| WorktreeSafetyAssessment {
            facts: vec![fact.into()],
            blockers: vec![fact.into()],
            removable: false,
        };
        // Nothing to lose: a missing checkout does not block removal.
        if !exists(path).unwrap_or(true) {
            return WorktreeSafetyAssessment {
                facts: vec![CHECKOUT_MISSING.into()],
                blockers: vec![],
                removable: true,
            };
        }
        if !path.is_dir() {
            return only(GIT_METADATA_INVALID);
        }
        if !path.join(".git").is_file()
            || git(path, &["rev-parse", "--is-inside-work-tree"]).as_deref() != Ok("true")
            || git(path, &["rev-parse", "--show-toplevel"])
                .ok()
                .and_then(|root| fs::canonicalize(root).ok())
                != fs::canonicalize(path).ok()
        {
            return only(GIT_METADATA_INVALID);
        }
        let mut facts = Vec::new();
        let mut blockers = Vec::new();
        // Repository config must not hide untracked work. Index trust flags can
        // suppress tracked-byte checks; classify them conservatively as dirty.
        let status = git(
            path,
            &[
                "status",
                "--porcelain",
                "--untracked-files=all",
                "--ignore-submodules=none",
            ],
        )
        .and_then(|status| git(path, &["ls-files", "-v", "-z"]).map(|files| (status, files)));
        match status {
            Ok((status, files))
                if status.is_empty()
                    && !files.split('\0').any(|entry| {
                        entry.starts_with('S')
                            || entry.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
                    }) =>
            {
                facts.push("clean");
            }
            Ok(_) => {
                facts.push("dirty");
                blockers.push("dirty");
            }
            Err(_) => {
                facts.push(GIT_METADATA_INVALID);
                blockers.push(GIT_METADATA_INVALID);
            }
        }
        // Offline: only what this clone already knows of its remotes.
        match git(
            path,
            &[
                "for-each-ref",
                "--contains",
                "HEAD",
                "--count=1",
                "--format=%(refname)",
                "refs/remotes",
            ],
        ) {
            Ok(found) if !found.is_empty() => facts.push("head-in-remote-branch"),
            Ok(_) => {
                facts.push("head-not-in-remote-branch");
                blockers.push("head-not-in-remote-branch");
            }
            Err(_) => {
                facts.push("head-containment-unknown");
                blockers.push("head-containment-unknown");
            }
        }
        WorktreeSafetyAssessment {
            removable: blockers.is_empty(),
            facts: facts.into_iter().map(str::to_owned).collect(),
            blockers: blockers.into_iter().map(str::to_owned).collect(),
        }
    }

    fn run_setup_hook(
        &self,
        path: &Path,
        hook: &str,
        project_slug: &str,
        record_id: u64,
        branch: &str,
        base: Option<&str>,
    ) -> Result<(), RegistrationError> {
        #[cfg(windows)]
        let mut command = {
            let mut command = Command::new("cmd");
            command.args(["/C", hook]);
            command
        };
        #[cfg(not(windows))]
        let mut command = {
            let mut command = Command::new("sh");
            command.args(["-c", hook]);
            command
        };
        let output = command
            .current_dir(path)
            .env("FORGE_PROJECT_SLUG", project_slug)
            .env("FORGE_RECORD_ID", record_id.to_string())
            .env("FORGE_WORKTREE_PATH", path)
            .env("FORGE_BRANCH", branch)
            .env("FORGE_BASE", base.unwrap_or_default())
            .output()
            .map_err(|error| {
                RegistrationError::new(
                    "setup-hook-failed",
                    format!("could not run the Project Setup Hook: {error}"),
                )
            })?;
        if output.status.success() {
            return Ok(());
        }
        Err(RegistrationError::new(
            "setup-hook-failed",
            format!(
                "the Project Setup Hook failed ({}); the checkout is kept, and `forge worktree create` again reruns the hook. End of its output:\n{}",
                output.status,
                tail(&output)
            ),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remove_reports_a_path_it_cannot_inspect_instead_of_calling_it_absent() {
        let folder = std::env::temp_dir().join(format!(
            "forge-worktree-remove-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let repository = folder.join("repository");
        fs::create_dir_all(&repository).unwrap();
        git(&repository, &["init", "-q"]).unwrap();
        let file = folder.join("file");
        fs::write(&file, "").unwrap();

        // Below a file, the path is not missing: it cannot exist, and Git cannot say why.
        let result = GitWorktreeAdapter.remove(&repository, &file.join("checkout"), true);

        fs::remove_dir_all(&folder).unwrap();
        assert_eq!(result.unwrap_err().code, "managed-worktree-unreadable");
    }
}
