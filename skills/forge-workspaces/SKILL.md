---
name: forge-workspaces
description: Make, inspect and remove Managed Worktrees of a Workspace's Projects through the forge-workspaces CLI. Use when asked to create a worktree for some work, to find which Workspace, Project or worktree the current folder is in, to check whether a worktree can be removed and remove it, or to check that forge-workspaces and forge-records agree on this machine's Workspaces and Projects.
---

# forge-workspaces

forge-workspaces knows the Workspaces on this machine, the Projects in each Workspace Root, and the Managed Worktrees made from each Project's Repository at `<workspace-root>/.forge-workspaces/<slug>/<worktree-id>`. It knows nothing of Records, Tasks or what a branch is for: the caller names every Worktree Id and branch. For flags, add `--help` to a command.

Every command takes `--json` and then prints one JSON object on standard output. Read it by key.

## Where am I

```sh
forge-workspaces here --json
```

- It names the `workspace`, plus the `project` inside a Repository and the `worktree` inside a Managed Worktree, whose `.worktree.id` is the Worktree Id.
- `not-in-workspace`: the folder is outside every Workspace Root. Ask which Workspace is meant; don't guess.
- A Worktree Id means only what its caller chose. The `forge-records` skill uses a Task's Record Identifier as the Worktree Id, so follow that skill to get from a worktree to its Task.

## Choose the Project

Commands on a Project take a Slug (`forge`) or a Project Reference (`factory/forge`).

- Inside a Workspace Root, a bare Slug is that Workspace's Project. A reference or `--workspace` naming another Workspace is refused with `other-workspace`: work on another Workspace from outside every root, or ask.
- Outside every root, a bare Slug is enough when only one Workspace has the Project. `ambiguous-workspace`: several have it, and the message lists them. Choose with `--workspace` if your work says which one is meant, else ask.
- `no-workspace`: outside every root, a command that names no Project, such as `project list`, needs `--workspace`.
- `selector-conflict`: `--workspace` and the reference name different Workspaces.

```sh
forge-workspaces project list --json
forge-workspaces project info forge --json
forge-workspaces worktree list --workspace factory --project forge --json
```

`project info` shows the Repository path, the Setup Hook and `facts`. `repository-missing` among the facts means no worktree can be made from it: tell the Operator. `unknown-project` means it isn't registered: ask, don't register it.

## Create a Managed Worktree

```sh
forge-workspaces worktree create forge 44 --branch task/44 --base main --json
forge-workspaces worktree create forge fix-login --branch fix/login --json
```

- `--branch` has no default: your workflow names it. The `forge-records` skill says which branch a Task uses.
- A new branch needs `--base`, the commit or branch it starts from, else `base-required`. A branch that exists is checked out as it is, and `--base` is then refused with `branch-exists`.
- Work in `.worktree.path`, and only once `.worktree.state` is `ready`.
- The Setup Hook runs in your environment, and its output goes to standard error.

### Run it again to repair

`create` is safe to repeat. On any failure, fix the cause and run it again with the same Project, Worktree Id and `--branch`, **without `--base`**:

```sh
forge-workspaces worktree create forge 44 --branch task/44 --json
```

- `ready`: it is returned unchanged. With `--base` that rerun is refused (`branch-exists`).
- `hook-pending`: the Setup Hook runs again.
- `cleanup-required` (a git step failed, `git-failed` with git's text) or `creating` (the daemon stopped midway): what was left is cleared and it is made again.
- `branch-mismatch`: another branch is at its HEAD, and nothing changed. Look with `worktree info` before choosing.
- Never remove a worktree to repair it.

### hook-pending

`setup-hook-failed` means the Project's Setup Hook failed in the new worktree, which stays `hook-pending`. The hook's output is on standard error.

- If the cause is yours to fix, such as a tool missing from your `PATH`, fix it and rerun `create`.
- If the hook itself is wrong, stop and tell the Operator with its output: changing it is theirs.
- Don't work in a `hook-pending` worktree, and don't run the hook's steps by hand instead.
- `--no-hook` leaves a new worktree `hook-pending` on purpose. Use it only when told to; a later `create` without it runs the hook.

## Inspect

```sh
forge-workspaces worktree info forge 44 --json
forge-workspaces worktree list --json
forge-workspaces worktree doctor --json
```

- `info` and `list` show each worktree's state, the branch at its HEAD, read live, and its Worktree Safety Assessment.
- `doctor` reports what disagrees between the Managed Worktrees, the Worktree Root and git. Each finding has a word, a message and a command to run, and doctor changes nothing. Rerun a suggested `create` yourself; take every other finding to the Operator.

## Worktree Safety Assessment

`.worktree.safety` holds `facts`, the `blockers` among them, and `removable`, true when nothing blocks.

| Fact | Blocks removal |
|---|---|
| `clean` | no |
| `dirty`: a change or an untracked file | yes |
| `head-in-remote-branch`: its HEAD commit is in some remote-tracking branch | no |
| `head-not-in-remote-branch` | yes |
| `head-containment-unknown` | yes |
| `checkout-missing`: nothing at its path | no |
| `git-metadata-invalid` | yes |
| `placement-invalid`: a link or a file redirects its layout | yes |

forge-workspaces runs no `git fetch`, so `head-in-remote-branch` is only as fresh as the Repository's remote-tracking branches. Nothing knows whether an agent is working in a worktree.

## Remove

```sh
forge-workspaces worktree remove forge 44 --json
```

- Remove a worktree only when its work is finished, as your workflow defines it, and its branch is pushed. The `forge-records` skill says when that is for a Task.
- `unsafe-removal` names the blockers, and nothing was removed. Commit and push, or leave the worktree; never reach for `--force`.
- A `cleanup-required` worktree, or one whose checkout is missing, is removed without force.
- The branch is always kept. Deleting it is the user's call.

## Failures

A failure prints `forge-workspaces: <word>: <message>` on standard error, maybe with a `hint:` line naming a command; with `--json`, the word is also in `.error.word`. Most words are refusals or failed steps: fix the cause and rerun, as above, or follow the hint. These need more:

- `usage`: wrong arguments. Check `--help`.
- `daemon-unavailable`, `version-mismatch`, `storage-error`, `unsupported`: stop and tell the Operator. `daemon-unavailable` is theirs to fix, with `forgeup start workspaces`; never start a daemon yourself.
- `unknown`, or a `daemon-unavailable` that says the operation may have completed: it may or may not have happened. Check with `worktree info` before running it again.

## Drift check

forge-workspaces and forge-records name the same Workspaces and Projects by convention only, and neither reads the other. When the Operator asks, and after a Workspace or Project was registered or moved, check that they agree by following [DRIFT-CHECK.md](DRIFT-CHECK.md). Never run it at session start. It only reports: every fix is the Operator's.

## Left to the Operator

Ask the Operator, naming the command, rather than running any of these:

- registering, moving or removing Workspaces and Projects, such as `forge-workspaces project add <slug> <path>`;
- setting or clearing a Setup Hook, with `forge-workspaces project edit <slug> --setup-hook <command>` or `--clear-setup-hook`;
- forced removal, `forge-workspaces worktree remove <slug> <worktree-id> --force`;
- adopting a worktree made by hand or lost from the database, `forge-workspaces worktree recover <slug> <worktree-id>`;
- fixing what the [drift check](DRIFT-CHECK.md) finds;
- starting, stopping and upgrading the daemon, through forgeup.

If a command you need is missing, report the gap rather than inventing one.
