//! Creating, inspecting and listing Managed Worktrees.
use super::{Operation, scope::Scope};
use crate::ids::Id;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Where a Managed Worktree is in its life, as the store holds it.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum State {
    /// Its row is committed and git may not have made it yet, or a crash stopped it.
    Creating,
    /// git made it, and its Project's Setup Hook has not yet succeeded in it.
    HookPending,
    /// It is ready for work.
    Ready,
    /// A step failed, and a rerun of `create` repairs it.
    CleanupRequired,
}

impl State {
    /// The state as it is printed and stored.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::Creating => "creating",
            Self::HookPending => "hook-pending",
            Self::Ready => "ready",
            Self::CleanupRequired => "cleanup-required",
        }
    }

    /// The state a stored text names, if it names one.
    pub(crate) fn parse(text: &str) -> Option<Self> {
        [
            Self::Creating,
            Self::HookPending,
            Self::Ready,
            Self::CleanupRequired,
        ]
        .into_iter()
        .find(|state| state.text() == text)
    }
}

/// A Managed Worktree as the caller sees it. A part added later, such as its safety, comes as a
/// new field, so the existing ones keep their meaning.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Worktree {
    /// Its Project's Reference, `<workspace-id>/<slug>`.
    pub(crate) project: String,
    pub(crate) workspace: Id,
    pub(crate) slug: Id,
    /// The Worktree Id.
    pub(crate) id: Id,
    /// Absolute: `<workspace-root>/.forge-workspaces/<slug>/<worktree-id>`.
    pub(crate) path: String,
    pub(crate) state: State,
    /// The branch checked out, read from its HEAD when the daemon answered: none when HEAD is
    /// detached or cannot be read.
    pub(crate) branch: Option<String>,
    /// Whether it can be removed without losing work, assessed when the daemon answered.
    pub(crate) safety: Safety,
}

/// One thing the Worktree Safety Assessment found, offline and without fetching.
#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub(crate) enum Fact {
    /// Nothing is at its fixed path, so nothing can be lost.
    CheckoutMissing,
    /// What is at its path is not a linked worktree of its Project's Repository rooted there, or
    /// the Repository is missing, so its state is unknown.
    GitMetadataInvalid,
    /// A symbolic link or something other than a directory redirects its layout.
    PlacementInvalid,
    /// No tracked change, untracked file or hidden tracked edit.
    Clean,
    Dirty,
    /// Its HEAD commit is in some remote-tracking branch.
    HeadInRemoteBranch,
    HeadNotInRemoteBranch,
    /// git could not say whether its HEAD is in a remote-tracking branch, as with an unborn HEAD.
    HeadContainmentUnknown,
}

impl Fact {
    /// The fact as it is printed.
    pub(crate) fn text(self) -> &'static str {
        match self {
            Self::CheckoutMissing => "checkout-missing",
            Self::GitMetadataInvalid => "git-metadata-invalid",
            Self::PlacementInvalid => "placement-invalid",
            Self::Clean => "clean",
            Self::Dirty => "dirty",
            Self::HeadInRemoteBranch => "head-in-remote-branch",
            Self::HeadNotInRemoteBranch => "head-not-in-remote-branch",
            Self::HeadContainmentUnknown => "head-containment-unknown",
        }
    }

    /// Whether the fact refuses removal without `--force`: work that may be lost, or an unknown.
    pub(crate) fn blocks_removal(self) -> bool {
        !matches!(
            self,
            Self::CheckoutMissing | Self::Clean | Self::HeadInRemoteBranch
        )
    }
}

/// The Worktree Safety Assessment: its facts in the order they were found, those that block
/// removal, and whether it is removable without `--force`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Safety {
    pub(crate) facts: Vec<Fact>,
    pub(crate) blockers: Vec<Fact>,
    pub(crate) removable: bool,
}

impl Safety {
    pub(crate) fn of(facts: Vec<Fact>) -> Self {
        let blockers: Vec<Fact> = facts
            .iter()
            .copied()
            .filter(|fact| fact.blocks_removal())
            .collect();
        Self {
            removable: blockers.is_empty(),
            facts,
            blockers,
        }
    }

    pub(crate) fn has(&self, fact: Fact) -> bool {
        self.facts.contains(&fact)
    }
}

/// Creates a Managed Worktree, or returns it unchanged when it already exists on that branch.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct CreateWorktree {
    pub(crate) scope: Scope,
    /// The Project's selector: a Slug or a Project Reference.
    pub(crate) project: String,
    pub(crate) id: String,
    pub(crate) branch: String,
    /// What a new branch starts from. Refused for a branch that exists.
    pub(crate) base: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct WorktreeCreated {
    pub(crate) worktree: Worktree,
    /// False when it already existed, as made by an earlier attempt.
    pub(crate) new: bool,
    /// When it is `hook-pending`, the Setup Hook the caller runs in it.
    pub(crate) setup_hook: Option<SetupHook>,
}

/// A Setup Hook to run in a `hook-pending` Managed Worktree. The caller runs it, in its own
/// environment, and reports success with [`HookSucceeded`].
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct SetupHook {
    /// What `sh -c` runs.
    pub(crate) command: String,
    /// The `FORGE_WORKSPACES_*` variables, added to the caller's environment.
    pub(crate) variables: BTreeMap<String, String>,
}

/// Moves a `hook-pending` Managed Worktree to `ready` once its Setup Hook succeeded. One already
/// `ready` is returned unchanged, so a lost answer can be asked for again.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct HookSucceeded {
    pub(crate) scope: Scope,
    /// The Project's selector: a Slug or a Project Reference.
    pub(crate) project: String,
    pub(crate) id: String,
}

impl Operation for HookSucceeded {
    const PATH: &'static str = "/worktree/hook-succeeded";
    type Answer = Worktree;
}

impl Operation for CreateWorktree {
    const PATH: &'static str = "/worktree/create";
    type Answer = WorktreeCreated;
}

/// Shows one Managed Worktree.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ShowWorktree {
    pub(crate) scope: Scope,
    pub(crate) project: String,
    pub(crate) id: String,
}

impl Operation for ShowWorktree {
    const PATH: &'static str = "/worktree/info";
    type Answer = Worktree;
}

/// Lists the selected Workspace's Managed Worktrees, or one Project's.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct ListWorktrees {
    pub(crate) scope: Scope,
    /// Only this Project's, by its selector.
    pub(crate) project: Option<String>,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct WorktreeList {
    pub(crate) workspace: Id,
    pub(crate) worktrees: Vec<Worktree>,
}

impl Operation for ListWorktrees {
    const PATH: &'static str = "/worktree/list";
    type Answer = WorktreeList;
}

/// Removes a Managed Worktree, its folder and git's registration of it, never its branch.
#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct RemoveWorktree {
    pub(crate) scope: Scope,
    pub(crate) project: String,
    pub(crate) id: String,
    /// Removes it even though its safety has blockers. Never a locked one, never through a link.
    pub(crate) force: bool,
}

#[derive(Debug, Deserialize, Serialize)]
pub(crate) struct WorktreeRemoved {
    /// The Managed Worktree as it was just before it was removed.
    pub(crate) worktree: Worktree,
    /// False when nothing was deleted from disk: nothing was at its path, or its layout is
    /// redirected and was left as it is.
    pub(crate) deleted_folder: bool,
}

impl Operation for RemoveWorktree {
    const PATH: &'static str = "/worktree/remove";
    type Answer = WorktreeRemoved;
}

#[cfg(test)]
mod tests {
    use super::{Fact, State};

    /// The user guide lists every fact, saying whether it blocks removal, and every state.
    #[test]
    fn the_readme_lists_every_fact_and_state() {
        let readme = include_str!("../../README.md");
        for fact in [
            Fact::CheckoutMissing,
            Fact::GitMetadataInvalid,
            Fact::PlacementInvalid,
            Fact::Clean,
            Fact::Dirty,
            Fact::HeadInRemoteBranch,
            Fact::HeadNotInRemoteBranch,
            Fact::HeadContainmentUnknown,
        ] {
            let blocks = if fact.blocks_removal() { "yes" } else { "no" };
            let row = readme
                .lines()
                .find(|line| line.starts_with(&format!("| `{}`", fact.text())))
                .unwrap_or_else(|| panic!("{}", fact.text()));
            assert!(row.ends_with(&format!(" | {blocks} |")), "{row}");
        }
        for state in [
            State::Creating,
            State::HookPending,
            State::Ready,
            State::CleanupRequired,
        ] {
            let item = format!("- `{}`: ", state.text());
            assert!(readme.contains(&item), "{item}");
        }
    }
}
