//! The commands that failures and findings suggest. Each names its Workspace, so that it works from
//! any folder the caller may run it in.
use crate::ids::Id;

/// The forge-workspaces command of these words in a Workspace.
pub(crate) fn in_workspace(workspace: &Id, words: &[&str]) -> String {
    format!(
        "forge-workspaces {} --workspace {workspace}",
        words.join(" ")
    )
}
