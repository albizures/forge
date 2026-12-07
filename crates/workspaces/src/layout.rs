//! Where Managed Worktrees live: the Worktree Root `<workspace-root>/.forge-workspaces/`.
use std::{ffi::OsStr, path::Path};

/// The Worktree Root's name inside a Workspace Root.
pub(crate) const WORKTREE_ROOT: &str = ".forge-workspaces";

/// Whether a canonical path is a Worktree Root or lies inside one, whichever Workspace's it is.
pub(crate) fn in_a_worktree_root(path: &Path) -> bool {
    path.components()
        .any(|component| component.as_os_str() == OsStr::new(WORKTREE_ROOT))
}

#[cfg(test)]
mod tests {
    use super::in_a_worktree_root;
    use std::path::Path;

    #[test]
    fn any_folder_named_like_a_worktree_root_counts() {
        assert!(in_a_worktree_root(Path::new("/w/.forge-workspaces")));
        assert!(in_a_worktree_root(Path::new(
            "/w/.forge-workspaces/forge/t1"
        )));
        assert!(!in_a_worktree_root(Path::new("/w/forge-workspaces")));
        assert!(!in_a_worktree_root(Path::new("/w/.forge-workspaces-x")));
    }
}
