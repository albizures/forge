-- One row per Managed Worktree. It holds no path, which is derived from the Workspace Root, the
-- Slug and the Worktree Id, and no branch or base, which git holds. A Worktree Id names one
-- Managed Worktree of a Project, and can be used again once its row is gone.
CREATE TABLE worktrees (
    workspace TEXT NOT NULL,
    slug TEXT NOT NULL,
    worktree TEXT NOT NULL CHECK (length(worktree) BETWEEN 1 AND 64),
    state TEXT NOT NULL CHECK (state IN ('creating', 'hook-pending', 'ready', 'cleanup-required')),
    PRIMARY KEY (workspace, slug, worktree),
    FOREIGN KEY (workspace, slug) REFERENCES projects (workspace, slug)
) STRICT;
