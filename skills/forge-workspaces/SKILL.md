---
name: forge-workspaces
description: Register Projects, and make, inspect and remove their Managed Worktrees, through the forge-workspaces CLI. Use when asked to create a worktree for some work, to find which Workspace, Project or worktree the current folder is in, to register a repository as a Project, to check whether a worktree can be removed and remove it, to check a Workspace Root's Root Links, or to check that forge-workspaces agrees on its Projects with forge-records or forge-memory, where they are used together.
---

# forge-workspaces

forge-workspaces knows the Workspaces on this machine, which Repository under each Workspace Root belongs to which Project, and the Managed Worktrees made from those Repositories at `<workspace-root>/.forge-workspaces/<project-id>/<worktree-id>`. It knows nothing of Records, Tasks, Memories or what a branch is for: the caller names every Worktree Id and branch. For flags, add `--help` to a command.

Every command takes `--json` and then prints one JSON object on standard output. Read it by key.

## Where am I

```sh
forge-workspaces here --json
```

- It names the `workspace`, plus the `project` inside a Repository and the `worktree` inside a Managed Worktree. `.project.id` is the Project Id and `.worktree.id` the Worktree Id.
- `.workspace.source_repository` is the Project whose Repository holds the Root Link List, with the same fields as `project`; `null` when no Repository holds one, or several do.
- No `project`: the folder is in the Workspace but in no linked Repository, as at its root. See [Choose the Project](#choose-the-project).
- `not-in-workspace`: the folder is outside every Workspace Root. Ask which Workspace is meant; don't guess.
- A Worktree Id means only what its caller chose. The `forge-records` skill uses a Task's Record Identifier as the Worktree Id, so follow that skill to get from a worktree to its Task.

## Choose the Project

A Project Id, such as `forge`, names the same Project in every Workspace. Each Workspace may link it to one Repository of its own, with its own Setup Hook and Managed Worktrees. Only `--workspace` names a Workspace: `factory/forge` is refused with `invalid-id`.

- Inside a Workspace Root, a Project Id means that Workspace's Project Link. `--workspace` naming another Workspace is refused with `other-workspace`: work on another Workspace from outside every root, or ask.
- Outside every root, a Project Id is enough when only one Workspace links the Project. `ambiguous-workspace`: several link it, and the message lists them. Choose with `--workspace` if your work says which one is meant, else ask.
- `no-workspace`: outside every root, `project add` and a command that names no Project, such as `project list`, need `--workspace`.
- `project list --all-workspaces` shows every Project Link on this machine from any folder, and only reads.

```sh
forge-workspaces project list --json
forge-workspaces project list --all-workspaces --json
forge-workspaces project info forge --json
forge-workspaces worktree list --workspace factory --project forge --json
```

`project info` shows the Repository path, the Setup Hook, `facts` and `other_workspaces`, the other Workspaces that link the Project. `repository-missing` among the facts means no worktree can be made from it: tell the Operator. `unknown-project` means this Workspace doesn't link it, though another may: look with `--all-workspaces`, then [register it](#register-a-project) if it belongs here.

## Register a Project

You may register a Project whose id the user confirmed.

1. **Propose an id.** Read `forge-workspaces project list --all-workspaces --json`, and the Projects of each other Tool the user uses Projects with. If one of them is this Project, propose its id. Else propose a short unused one, such as `forge`: it can never be renamed, and two Projects under one id become one.
2. **Get it confirmed.** Ask the user to confirm the id, the Repository and, unless you know, which Tools they use Projects with. An installed Tool isn't necessarily one of them.
3. **Run `project add` in each of those Tools**, and only those. Here it takes the id and the Repository's top level, from inside the Workspace Root, or from outside every root with `--workspace`:

   ```sh
   forge-workspaces project add forge /home/me/work/factory/forge --json
   ```

   In forge-records it is `forge-records project add <project-id>`, and in forge-memory `forge-memory project add <project-id>`. For any other Tool, follow its own skill.

Done when every Tool named in step 2 lists the id.

- Repeating the same add is safe (`added: false`). After a failure, fix the cause and repeat it.
- `project-exists`: the id is linked here already, to another Repository or with a Setup Hook. `repository-registered`: the Repository already belongs to another Project. Either way look with `project list`: use what is registered if it is right, else ask.
- `other_workspaces` in the answer names the other Workspaces that link this id. If you didn't expect any, tell the user: they may be two different Projects under one id.
- Add without a Setup Hook: setting one is the Operator's.

To offer Projects for registering, list the repositories under the Workspace Root and leave out the linked ones:

```sh
find /home/me/work/factory -name .forge-workspaces -prune -o -name .git -type d -print -prune
```

A repository that no Project links is not a fault.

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

## Root Links

Root Links are the symbolic links at a Workspace Root to the shared files, such as `AGENTS.md` and skills, kept in one Repository, the Source Repository, and named by its `root-links.json`.

```sh
forge-workspaces root-link check --json
```

- You may run `check` freely: it changes nothing. It exits 0 with or without findings; read `.findings`, each with a `word`, a `path` and a `message`.
- `root-link-missing`: nothing is at that path yet. Tell the user; making it is theirs.
- `in-the-way`, `parent-not-folder`: something the Operator made stands where a Root Link goes. Tell the user, with the message; never move or delete it yourself.
- `invalid-entry`: an entry of `root-links.json` can never be made; the message says why. `path` is the Root Link's path, or the list's own when that path can't be used. Tell the user; it is fixed in the list.
- `cannot-inspect`: something couldn't be looked at; `path` and the message say what. It may be a folder or an unlisted link at the root, a Root Link's own path (a link there that can't be resolved), a listed target, the Source Repository (the message says what wasn't checked), or one Tracked Link in it. Tell the user, with the message; change nothing yourself.
- `leftover`: a link the list no longer names still leads into the Source Repository. It is kept; tell the user, who decides whether to delete it. `create` lists them in its `leftovers` and makes the missing Root Links anyway.
- `tracked-link-outside`, `tracked-link-broken`, `tracked-link-absolute`: a Tracked Link, a link git tracks in the Source Repository, at `path`, will break in another clone. Tell the user; it is fixed in that Repository, not at the root. They never block `create`.
- Run `forge-workspaces root-link create` only when the user asks: it changes the root under every session working there.
- `no-source-repository`, `ambiguous-source-repository`, `invalid-root-link-list`, `repository-missing`, `root-links-blocked`: tell the Operator, with the message. `root-links-blocked` means `create` wrote nothing; `check --json` lists every problem.

## Failures

A failure prints `forge-workspaces: <word>: <message>` on standard error, maybe with a `hint:` line naming a command; with `--json`, the word is also in `.error.word`. Most words are refusals or failed steps: fix the cause and rerun, as above, or follow the hint. These need more:

- `usage`: wrong arguments. Check `--help`.
- `daemon-unavailable`, `version-mismatch`, `storage-error`, `unsupported`: stop and tell the Operator. `daemon-unavailable` is theirs to fix, with `forgeup start workspaces`; never start a daemon yourself.
- `unknown`, or a `daemon-unavailable` that says the operation may have completed: it may or may not have happened. Check with `worktree info` before running it again.

## Drift check

forge-workspaces names the same Projects as forge-records and forge-memory by convention only, and none of them reads another. Check that the Projects of forge-workspaces and one of those agree by following [DRIFT-CHECK.md](DRIFT-CHECK.md), only when the user says they use the two together: having both installed is not enough, so ask if you don't know. Run it when the Operator asks, or after a Project was added, changed or removed in either. Never run it at session start.

## Left to the Operator

Ask the Operator, naming the command, rather than running any of these:

- moving or removing a Project, `forge-workspaces project move <project-id> <path>` or `forge-workspaces project remove <project-id>`;
- everything that changes a Workspace: `workspace add`, `workspace move` and `workspace remove`;
- making Root Links, `forge-workspaces root-link create`, unless the user asked you to;
- setting or clearing a Setup Hook, with `forge-workspaces project edit <project-id> --setup-hook <command>` or `--clear-setup-hook`;
- forced removal, `forge-workspaces worktree remove <project-id> <worktree-id> --force`;
- adopting a worktree made by hand or lost from the database, `forge-workspaces worktree recover <project-id> <worktree-id>`;
- fixing what the [drift check](DRIFT-CHECK.md) finds, except adding a confirmed id that forge-records or forge-memory lacks;
- starting, stopping and upgrading the daemon, through forgeup.

If a command you need is missing, report the gap rather than inventing one.
