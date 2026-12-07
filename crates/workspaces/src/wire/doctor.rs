//! Reporting drift in a Workspace without changing anything.
use super::{Operation, scope::Scope};
use crate::ids::Id;
use serde::{Deserialize, Serialize};

/// Reports drift in the selected Workspace, or only one Project's.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct Doctor {
    pub(crate) scope: Scope,
    /// Only this Project's, by its selector.
    pub(crate) project: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct DoctorReport {
    pub(crate) workspace: Id,
    /// In a fixed order: the Worktree Root's, then each Project's by Slug.
    pub(crate) findings: Vec<Finding>,
}

impl Operation for Doctor {
    const PATH: &'static str = "/worktree/doctor";
    type Answer = DoctorReport;
}

/// One piece of drift, with a command that repairs it or shows what to do.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Finding {
    pub(crate) word: Drift,
    /// The Project Reference it is about, if it is about a Project.
    pub(crate) project: Option<String>,
    /// The Worktree Id it is about, if it is about a Managed Worktree or its fixed path.
    pub(crate) worktree: Option<Id>,
    /// The absolute path it is about, if any.
    pub(crate) path: Option<String>,
    pub(crate) message: String,
    /// A `forge-workspaces` or `git` command to run next.
    pub(crate) suggestion: String,
}

/// The stable word of a finding.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Drift {
    /// A Managed Worktree is `creating`, `hook-pending` or `cleanup-required`.
    WorktreeNotReady,
    /// Nothing is at a Managed Worktree's fixed path.
    CheckoutMissing,
    /// What is at a Managed Worktree's fixed path is no linked worktree of its Project's
    /// Repository rooted there.
    GitMetadataInvalid,
    /// A symbolic link or something other than a directory redirects the layout.
    PlacementInvalid,
    /// A directory under the Worktree Root that no Managed Worktree or Project has.
    UnknownDirectory,
    /// The Worktree Root's `.gitignore` is gone.
    GitignoreMissing,
    /// The Worktree Root's `.gitignore` holds something other than `*`.
    GitignoreAltered,
    /// A Project's Repository is no longer at its registered path.
    RepositoryMissing,
    /// A Repository's git has a worktree registered in the Worktree Root that the store does not.
    UnknownGitWorktree,
}

impl Drift {
    /// The word as it is printed.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::WorktreeNotReady => "worktree-not-ready",
            Self::CheckoutMissing => "checkout-missing",
            Self::GitMetadataInvalid => "git-metadata-invalid",
            Self::PlacementInvalid => "placement-invalid",
            Self::UnknownDirectory => "unknown-directory",
            Self::GitignoreMissing => "gitignore-missing",
            Self::GitignoreAltered => "gitignore-altered",
            Self::RepositoryMissing => "repository-missing",
            Self::UnknownGitWorktree => "unknown-git-worktree",
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Drift;

    /// The user guide lists every finding word.
    #[test]
    fn the_readme_lists_every_finding_word() {
        let readme = include_str!("../../README.md");
        for word in [
            Drift::WorktreeNotReady,
            Drift::CheckoutMissing,
            Drift::GitMetadataInvalid,
            Drift::PlacementInvalid,
            Drift::UnknownDirectory,
            Drift::GitignoreMissing,
            Drift::GitignoreAltered,
            Drift::RepositoryMissing,
            Drift::UnknownGitWorktree,
        ] {
            let row = format!("| `{}` |", word.text());
            assert!(readme.contains(&row), "{row}");
        }
    }
}
