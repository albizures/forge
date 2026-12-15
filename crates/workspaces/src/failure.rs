//! How a command fails: a stable failure word, its exit code, why, and what to run next.
use serde::{Deserialize, Serialize};
use std::fmt;

#[expect(
    clippy::cast_possible_truncation,
    reason = "the contract's exit code is 8"
)]
const NEEDS_OPERATOR: u8 = forge_tool_contract::NEEDS_OPERATOR_EXIT_CODE as u8;

/// The stable failure word a failure is known by, on standard error and in `--json`.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Word {
    /// A rule other than the named ones below refused it, such as a held lock.
    Refused,
    /// The arguments are not a command.
    Usage,
    /// An id breaks the id rule.
    InvalidId,
    /// A path cannot be carried as text.
    InvalidPath,
    /// The Workspace Id is registered with another root.
    WorkspaceExists,
    /// The root does not exist.
    RootMissing,
    /// The root exists and is no directory.
    RootNotDirectory,
    /// The root is inside another Workspace's root, or holds one.
    RootOverlap,
    /// The root is inside a Worktree Root.
    RootInWorktreeRoot,
    /// The working directory is inside no Workspace Root, and nothing names the Workspace that the
    /// command needs.
    NoWorkspace,
    /// The working directory is inside no Workspace Root, nothing names a Workspace, and several
    /// have the Project.
    AmbiguousWorkspace,
    /// Inside a Workspace Root, `--workspace` names another Workspace.
    OtherWorkspace,
    /// The working directory is inside no Workspace Root, where `here` has nothing to report.
    NotInWorkspace,
    /// No Workspace is registered with this id.
    UnknownWorkspace,
    /// The Workspace, or every Workspace when none is selected, links no Project with
    /// this id.
    UnknownProject,
    /// The Project is registered in the Workspace with another Repository or Setup Hook.
    ProjectExists,
    /// The Repository is already registered as another Project of the Workspace.
    RepositoryRegistered,
    /// The path does not exist.
    PathMissing,
    /// The Repository resolves to a path outside the Workspace Root.
    RepositoryOutsideRoot,
    /// The Repository is inside a Worktree Root.
    RepositoryInWorktreeRoot,
    /// The path is no git repository.
    NotARepository,
    /// The path is inside a repository, below its top level.
    NotRepositoryTopLevel,
    /// The path is a linked worktree, not a repository's main worktree.
    LinkedWorktree,
    /// The path is a bare repository, which has no worktree.
    BareRepository,
    /// A Setup Hook is empty.
    InvalidSetupHook,
    /// The Project's Repository is no longer at its registered path.
    RepositoryMissing,
    /// The Project has no Managed Worktree with this Worktree Id.
    UnknownWorktree,
    /// A branch name is not one git allows.
    InvalidBranch,
    /// A base cannot be a revision.
    InvalidBase,
    /// `--base` was given for a branch that exists, which is checked out as it is.
    BranchExists,
    /// A new branch was named without `--base` to start it from.
    BaseRequired,
    /// The Managed Worktree exists with another branch at its HEAD.
    BranchMismatch,
    /// The Managed Worktree's layout is redirected by a link, or is not made of directories.
    PlacementInvalid,
    /// Something no Managed Worktree of the store is already at the fixed path.
    WorktreePathOccupied,
    /// The Project already has a Managed Worktree with this Worktree Id, so it is not adopted.
    WorktreeExists,
    /// What is at the fixed path is a git worktree, but no linked worktree of the Project's
    /// Repository.
    NotALinkedWorktree,
    /// `recover --run-hook` of a worktree whose HEAD is detached: no `create` could repeat its
    /// hook with a branch.
    DetachedHead,
    /// No Project of the Workspace has a Root Link List at its Repository's top level.
    NoSourceRepository,
    /// Several Projects of the Workspace have a Root Link List at their Repository's top level.
    AmbiguousSourceRepository,
    /// The Root Link List can't be read, is not valid JSON, or is not a JSON object.
    InvalidRootLinkList,
    /// Something at the Workspace Root is in the way of its Root Links, so `root-link create`
    /// wrote nothing.
    RootLinksBlocked,
    /// The Workspace or Project still has Managed Worktrees, so it cannot be moved or removed.
    ManagedWorktreesExist,
    /// A git command failed; the message holds git's own text.
    GitFailed,
    /// The Setup Hook did not succeed, and the Managed Worktree stays `hook-pending`.
    SetupHookFailed,
    /// The Managed Worktree's safety has blockers, and `--force` was not given.
    UnsafeRemoval,
    /// git has the worktree at the path locked, so nothing there is deleted, even with
    /// `--force`.
    WorktreeLocked,
    /// No daemon can be reached, or it closed the connection before answering.
    DaemonUnavailable,
    VersionMismatch,
    StorageError,
    /// This system cannot do it.
    Unsupported,
    /// Something went wrong that is none of the above.
    Unknown,
    /// The daemon's database could not be moved to its schema. Only starting a daemon ends so.
    MigrationFailed,
    /// The daemon's database is not one it may use, and was left untouched. Only starting a
    /// daemon ends so.
    StoreRefused,
}

impl Word {
    /// The exit code that goes with the word.
    #[must_use]
    pub const fn exit_code(self) -> u8 {
        match self {
            Self::Refused
            | Self::InvalidId
            | Self::InvalidPath
            | Self::WorkspaceExists
            | Self::RootMissing
            | Self::RootNotDirectory
            | Self::RootOverlap
            | Self::RootInWorktreeRoot
            | Self::NoWorkspace
            | Self::AmbiguousWorkspace
            | Self::OtherWorkspace
            | Self::NotInWorkspace
            | Self::UnknownWorkspace
            | Self::UnknownProject
            | Self::ProjectExists
            | Self::RepositoryRegistered
            | Self::PathMissing
            | Self::RepositoryOutsideRoot
            | Self::RepositoryInWorktreeRoot
            | Self::NotARepository
            | Self::NotRepositoryTopLevel
            | Self::LinkedWorktree
            | Self::BareRepository
            | Self::InvalidSetupHook
            | Self::RepositoryMissing
            | Self::UnknownWorktree
            | Self::InvalidBranch
            | Self::InvalidBase
            | Self::BranchExists
            | Self::BaseRequired
            | Self::BranchMismatch
            | Self::PlacementInvalid
            | Self::WorktreePathOccupied
            | Self::WorktreeExists
            | Self::NotALinkedWorktree
            | Self::DetachedHead
            | Self::ManagedWorktreesExist
            | Self::GitFailed
            | Self::SetupHookFailed
            | Self::UnsafeRemoval
            | Self::WorktreeLocked
            | Self::NoSourceRepository
            | Self::AmbiguousSourceRepository
            | Self::InvalidRootLinkList
            | Self::RootLinksBlocked => 1,
            Self::Usage => 2,
            Self::DaemonUnavailable
            | Self::VersionMismatch
            | Self::StorageError
            | Self::Unsupported => 6,
            Self::Unknown => 7,
            // The contract's own code, so that a supervisor can tell them from what a restart may
            // cure.
            Self::MigrationFailed | Self::StoreRefused => NEEDS_OPERATOR,
        }
    }

    /// The word as it is printed.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Refused => "refused",
            Self::Usage => "usage",
            Self::InvalidId => "invalid-id",
            Self::InvalidPath => "invalid-path",
            Self::WorkspaceExists => "workspace-exists",
            Self::RootMissing => "root-missing",
            Self::RootNotDirectory => "root-not-directory",
            Self::RootOverlap => "root-overlap",
            Self::RootInWorktreeRoot => "root-in-worktree-root",
            Self::NoWorkspace => "no-workspace",
            Self::AmbiguousWorkspace => "ambiguous-workspace",
            Self::OtherWorkspace => "other-workspace",
            Self::NotInWorkspace => "not-in-workspace",
            Self::UnknownWorkspace => "unknown-workspace",
            Self::UnknownProject => "unknown-project",
            Self::ProjectExists => "project-exists",
            Self::RepositoryRegistered => "repository-registered",
            Self::PathMissing => "path-missing",
            Self::RepositoryOutsideRoot => "repository-outside-root",
            Self::RepositoryInWorktreeRoot => "repository-in-worktree-root",
            Self::NotARepository => "not-a-repository",
            Self::NotRepositoryTopLevel => "not-repository-top-level",
            Self::LinkedWorktree => "linked-worktree",
            Self::BareRepository => "bare-repository",
            Self::InvalidSetupHook => "invalid-setup-hook",
            Self::RepositoryMissing => "repository-missing",
            Self::UnknownWorktree => "unknown-worktree",
            Self::InvalidBranch => "invalid-branch",
            Self::InvalidBase => "invalid-base",
            Self::BranchExists => "branch-exists",
            Self::BaseRequired => "base-required",
            Self::BranchMismatch => "branch-mismatch",
            Self::PlacementInvalid => "placement-invalid",
            Self::WorktreePathOccupied => "worktree-path-occupied",
            Self::WorktreeExists => "worktree-exists",
            Self::NotALinkedWorktree => "not-a-linked-worktree",
            Self::DetachedHead => "detached-head",
            Self::ManagedWorktreesExist => "managed-worktrees-exist",
            Self::GitFailed => "git-failed",
            Self::SetupHookFailed => "setup-hook-failed",
            Self::UnsafeRemoval => "unsafe-removal",
            Self::WorktreeLocked => "worktree-locked",
            Self::NoSourceRepository => "no-source-repository",
            Self::AmbiguousSourceRepository => "ambiguous-source-repository",
            Self::InvalidRootLinkList => "invalid-root-link-list",
            Self::RootLinksBlocked => "root-links-blocked",
            Self::DaemonUnavailable => "daemon-unavailable",
            Self::VersionMismatch => "version-mismatch",
            Self::StorageError => "storage-error",
            Self::Unsupported => "unsupported",
            Self::Unknown => "unknown",
            Self::MigrationFailed => "migration-failed",
            Self::StoreRefused => "store-refused",
        }
    }
}

/// A command that did not do what was asked.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub struct Failure {
    /// What kind of failure it is.
    pub word: Word,
    /// Why, in words for the caller.
    pub message: String,
    /// What the caller could run next, if anything. Human output only.
    pub hint: Option<String>,
}

impl Failure {
    pub(crate) fn new(word: Word, message: impl Into<String>) -> Self {
        Self {
            word,
            message: message.into(),
            hint: None,
        }
    }

    pub(crate) fn refused(message: impl Into<String>) -> Self {
        Self::new(Word::Refused, message)
    }

    pub(crate) fn hint(mut self, hint: impl Into<String>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

/// Without the program's name, which the CLI puts before it.
impl fmt::Display for Failure {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.word.text(), self.message)?;
        if let Some(hint) = &self.hint {
            write!(formatter, "\nhint: {hint}")?;
        }
        Ok(())
    }
}

impl std::error::Error for Failure {}

#[cfg(test)]
mod tests {
    use super::Word;

    const EVERY_WORD: [Word; 53] = [
        Word::Refused,
        Word::Usage,
        Word::InvalidId,
        Word::InvalidPath,
        Word::WorkspaceExists,
        Word::RootMissing,
        Word::RootNotDirectory,
        Word::RootOverlap,
        Word::RootInWorktreeRoot,
        Word::NoWorkspace,
        Word::AmbiguousWorkspace,
        Word::OtherWorkspace,
        Word::NotInWorkspace,
        Word::UnknownWorkspace,
        Word::UnknownProject,
        Word::ProjectExists,
        Word::RepositoryRegistered,
        Word::PathMissing,
        Word::RepositoryOutsideRoot,
        Word::RepositoryInWorktreeRoot,
        Word::NotARepository,
        Word::NotRepositoryTopLevel,
        Word::LinkedWorktree,
        Word::BareRepository,
        Word::InvalidSetupHook,
        Word::RepositoryMissing,
        Word::UnknownWorktree,
        Word::InvalidBranch,
        Word::InvalidBase,
        Word::BranchExists,
        Word::BaseRequired,
        Word::BranchMismatch,
        Word::PlacementInvalid,
        Word::WorktreePathOccupied,
        Word::WorktreeExists,
        Word::NotALinkedWorktree,
        Word::DetachedHead,
        Word::ManagedWorktreesExist,
        Word::GitFailed,
        Word::SetupHookFailed,
        Word::UnsafeRemoval,
        Word::WorktreeLocked,
        Word::NoSourceRepository,
        Word::AmbiguousSourceRepository,
        Word::InvalidRootLinkList,
        Word::RootLinksBlocked,
        Word::DaemonUnavailable,
        Word::VersionMismatch,
        Word::StorageError,
        Word::Unsupported,
        Word::Unknown,
        Word::MigrationFailed,
        Word::StoreRefused,
    ];

    /// The printed word and the JSON word are one word.
    #[test]
    fn every_word_is_printed_as_it_is_serialised() {
        for word in EVERY_WORD {
            assert_eq!(
                serde_json::to_value(word).unwrap(),
                serde_json::Value::from(word.text())
            );
        }
    }

    /// Skills test for the words, so the user guide lists every one with its exit code.
    #[test]
    fn the_readme_lists_every_word_with_its_exit_code() {
        let readme = include_str!("../README.md");
        for word in EVERY_WORD {
            let row = format!("| `{}` | {} |", word.text(), word.exit_code());
            assert!(readme.contains(&row), "{row}");
        }
    }
}
