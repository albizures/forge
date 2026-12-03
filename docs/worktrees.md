# Managed Worktrees

Forge creates and tracks one Managed Worktree for an Open or In Progress Task
scoped to exactly one Project, but only when a command asks. Nothing creates or
removes a checkout by itself, and a checkout never refuses a Task's start or
completion. Its only placement is:

```text
<workspace-root>/.forge/worktrees/<project-slug>/<record-id>
```

The base belongs to the Forge Workspace, not each nested Project. A Project may
be the Workspace root itself. Identical Project slugs in separate Workspaces
have separate checkout paths and claims. Worktree roots are not configurable;
external `--path`, `--root`, and copy-manifest placement overrides are unavailable.
Forge runs no `git fetch` and no `gh`, and makes no network call.

## Select and create

Select a Workspace explicitly with `--workspace`, or run inside its canonical
root. Outside Workspaces, selection is required; there is no saved default.
Worktree IDs must belong to the selected Workspace. Lists and doctor operations
inspect only that Workspace, including when cwd is within a nested Project.
Inside a claimed checkout, Forge selects that claim's Project.

```sh
forge worktree create <task-id> --workspace personal --base main
forge worktree create <task-id> --workspace personal --branch feat/forge-41
forge worktree info <task-id> --workspace personal
```

All worktree commands accept `--json`. `--branch` defaults to
`feat/forge-<record-id>`. An existing branch is checked out as it is, and giving
`--base` then is refused; a new branch needs `--base`. Forge stores neither the
branch nor the base. Unfinished prerequisites do not refuse creation; a Done
Task is refused. Repeating creation for an active claim returns it.

Creation errors carry Git's own text. A failing Setup Hook keeps the checkout and
its claim (`cleanup-required`), and its error ends with the hook's output. Running
`create` again retries: with a valid checkout it reruns the hook there and deletes
nothing; without one it starts again, first deleting a leftover directory at the
fixed path and Git's stale registration of it. A locked worktree is refused
instead. Forge posts no Comment about it.

Forge validates canonical existing ancestors before creating missing directories
or invoking Git. Symlinks redirecting `.forge`, `worktrees`, the Project folder,
or the checkout itself are rejected, including dangling links. Recovery also
rejects redirected or out-of-layout paths; restore the fixed placement before
retrying. Removal never deletes anything there (see below). Unrelated manual Git operations are not policed, and
no Project or Workspace root may lie under a folder named `.forge`.

## Inspect and remove

```sh
forge worktree list
forge worktree doctor
forge worktree remove <task-id>
```

`list` shows every claim with its state, its Task's status and its safety:
`facts`, `blockers` and `removable`. `doctor` reports claims that are not
`active`, missing or invalid checkouts, and directories at the fixed layout that
no claim owns. It changes nothing.

Removal is local and offline. It refuses a dirty checkout (`dirty`), a HEAD not
contained in any remote-tracking branch this clone knows (`head-not-in-remote-branch`;
nothing is fetched), and a Task that is In Progress (`task-in-progress`). When
those facts are unknown, it refuses too: invalid Git metadata
(`git-metadata-invalid`), a containment check that failed
(`head-containment-unknown`), or a checkout outside the fixed layout
(`placement-invalid`). A missing checkout has nothing to lose and is not refused.
`remove --force` overrides all of these, in any claim state, and clears the
claim. Branches are never deleted. A directory whose Git metadata is invalid is
deleted raw only with `--force`, a checkout outside the fixed layout is never
deleted, and a locked worktree is never deleted. Task completion keeps the claim and checkout.

## Setup hooks and recovery

Project Setup Hooks run through the platform shell in the new checkout, only
during an explicit `create`, with no timeout:

```sh
forge project setup-hook set --workspace personal --project alpha 'cargo fetch'
forge project setup-hook show --workspace personal --project alpha
forge project setup-hook clear --workspace personal --project alpha
```

Hooks receive `FORGE_PROJECT_SLUG` (the qualified Project reference),
`FORGE_RECORD_ID`, `FORGE_WORKTREE_PATH`, `FORGE_BRANCH`, and `FORGE_BASE`
(empty for an existing branch).

```sh
forge worktree recover <task-id>
```

Recovery adopts an unclaimed checkout at the Task's fixed path if it is a
checkout of the Project's repository, on whatever branch it has.
