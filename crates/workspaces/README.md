# forge-workspaces

For the Operator: the person who runs forge-workspaces on a machine, and for whoever writes the
agents' instructions for it. Terms are in its [glossary](CONTEXT.md); why Setup Hooks run in the
caller is in [ADR-0001](docs/adr/0001-setup-hooks-run-in-the-caller.md).

forge-workspaces registers the folders on this machine where agents work. A Workspace has a
Workspace Root, the folder where agent sessions for it start. A Project Link ties a Project, named
by one Project Id such as `forge`, to a Repository inside that root, with an optional Setup Hook.
One Project may be linked in several Workspaces. Managed Worktrees are linked git worktrees of that
Repository at a fixed place, `<workspace-root>/.forge-workspaces/<project-id>/<worktree-id>`.
It is a Tool of the Forge family, named `workspaces`, and its program is `forge-workspaces`. It
depends on no other Tool and on no part of Forge but the
[Tool Contract](../../docs/tool-contract.md): what Tools may share is in
[ADR-0007](../../docs/adr/0007-what-tools-may-share.md). A Project Id means the same in another
Tool only because you register it alike there
([ADR-0008](../../docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md)). A Workspace
Id means something on this machine only, and no other Tool reads it.

The daemon is `forge-workspaces daemon run`, kept running by forgeup or by a supervisor of your
own. No other command starts it. It alone opens the database and runs git; the CLI is its client,
and runs only Setup Hooks. It stores no Remote URL, and runs no `git fetch` or other network
command.

Everything is kept in one directory: the socket `workspaces.sock`, the lock `workspaces.lock`, the
database `workspaces.sqlite3`, `backups/` and `set-aside/`. Under forgeup it is the Profile's, by
default `~/.local/share/forge/profiles/default/workspaces/`. The examples below use that one; for
another Profile or Forge Home, use its `profiles/<profile>/workspaces/`.

Agents learn it from the [`forge-workspaces` skill](../../skills/forge-workspaces/SKILL.md), and from
`forge-workspaces --help`. The skill lets an agent register a Project whose id its user confirmed.
Workspaces, Setup Hooks, `--force`, `recover`, moving, editing and removing Projects, and making
Root Links with `root-link create` stay yours: agents run `root-link create` only when you ask.
Agents may run `root-link check` freely.

## Install

Set up forgeup once, as in the [README](../../README.md#tool-manager-forgeup). Then, from a clean
checkout of `main` of the Forge repository, with the Rust version in `rust-toolchain.toml`:

```sh
git status --short --branch
cargo build --release --locked -p forge-workspaces
forgeup install target/release/forge-workspaces
forgeup pin workspaces 0.1.0+2222222
forgeup start workspaces
forge-workspaces daemon status
```

- The first command must show `main` and no changed files. The binary records its commit, and a
  build with changed files is installed as a dirty one.
- `install` prints the build's key. Pin that key, or any unique prefix of it, here `0.1.0+2222222`.
- `start` returns once the daemon answers with the pinned build. It starts again at login.
- `forge-workspaces` is forgeup's Tool Shim: it runs the pinned build against the Profile's
  directory. `forge-workspaces daemon status` shows the build of the command and of the daemon, its
  uptime and directory, or why none is reached. `forgeup status` shows the same for every Tool.

The log goes to the service manager, and holds Workspace Ids, Project Ids, Worktree Ids, operations and
results, never Setup Hooks or environment values:

```sh
forgeup logs workspaces
```

`FORGE_WORKSPACES_LOG` sets how much is logged: `off`, `error`, `warn`, `info` (the default),
`debug` or `trace`. Any other value stops the daemon at start with `usage`. Under forgeup, add it to
`~/.config/environment.d/forge.conf`, where forgeup's setup puts the service manager's `PATH`:

```ini
FORGE_WORKSPACES_LOG=debug
```

Then have the service manager read that file again, and restart the daemon:

```sh
systemctl --user daemon-reload
forgeup restart workspaces
```

## Workspaces and Projects

Register a Workspace with its root, then its Projects with their Repositories. From the root:

```sh
cd /home/me/work/factory
forge-workspaces workspace add factory
forge-workspaces project add forge forge
forge-workspaces project add life-engine life-engine --setup-hook 'pnpm install --frozen-lockfile'
forge-workspaces project list
forge-workspaces project info forge
```

- Workspace Ids, Project Ids and Worktree Ids follow one rule: 1 to 64 ASCII letters, digits, `-` and
  `_`, starting with a letter or digit. None of them can be renamed, and a Workspace has no other
  name.
- `workspace add <id> [<root>]` takes the current directory when no root is given. The root must
  be an existing directory, is kept with symbolic links resolved, and may not lie inside another
  Workspace's root, hold one, or lie inside a Worktree Root. Adding the same id with the same root
  again changes nothing and succeeds (`"added":false`).
- `project add <project-id> [<path>]` links the Project in the Workspace. It takes the current directory when no path is given. The Repository
  must be inside the Workspace Root, at any depth, once links are resolved, and must be the top
  level of a repository's main worktree: a subdirectory of a repository, a linked worktree, a bare
  repository, a path inside the Worktree Root and a path registered as another Project are refused.
  Its path is kept relative to the root, so `workspace move` carries it along. Adding the same
  Project with the same path and Setup Hook again changes nothing and succeeds (`"added":false`).
- A Workspace Root that is itself a repository's top level can be a Project with path `.`, and
  repositories nested in it further Projects.
- In one Workspace a Project has one Repository, and a Repository one Project. The same Project can
  be linked in another Workspace too, with a clone in that root, its own Setup Hook and its own
  Managed Worktrees: add it there under the same id.
- `project list` shows the fact `repository-missing` for a Project whose Repository is no longer at
  its path. Its Managed Worktrees can't be created or recovered, until `project move` points it at
  the Repository's new place or `project remove` drops it.

Change or remove Projects and Workspaces:

```sh
forge-workspaces project edit forge --setup-hook 'cargo fetch'
forge-workspaces project edit forge --clear-setup-hook
forge-workspaces project move forge tools/forge
forge-workspaces project remove forge
forge-workspaces workspace list
forge-workspaces workspace move factory /home/me/src/factory
forge-workspaces workspace remove factory
```

- `project move` applies the `project add` rules at the new path, in the same root.
  `workspace move` applies the `workspace add` rules to the new root, and refuses unless every
  Project's Repository is at its same relative path under it.
- All four `move` and `remove` commands are refused with `managed-worktrees-exist` while the Project
  or Workspace has Managed Worktrees, in any state. Remove those first; there is no `--force`.
- `workspace remove` removes its Projects with it. No `remove` touches a folder.
- Repeating a `move` that is already done succeeds and says so (`"moved":false`). A `move` or
  `remove` of a Workspace or Project that is not registered is refused with `unknown-workspace` or
  `unknown-project`, so repeating a `remove` that is done, or a typo'd id, never reports success.

With `--json`, a Project is shown as

```json
{"facts":[],"id":"forge","repository":"forge","repository_path":"/home/me/work/factory/forge","setup_hook":null,"workspace":"factory"}
```

where `id` is the Project Id, `repository` is relative to the root, `setup_hook` is the command or `null`, and `facts` holds
`repository-missing` when it applies. The commands answer:

| Command | `--json` answer |
| --- | --- |
| `workspace add` | `{"added":true,"workspace":{"id":"factory","root":"/home/me/work/factory"}}` |
| `workspace list` | `{"workspaces":[{"id":"factory","root":"/home/me/work/factory"}]}` |
| `workspace move` | `{"moved":true,"workspace":{"id":…,"root":…}}` |
| `workspace remove` | `{"removed":true,"workspace":"factory"}` |
| `project add` | `{"added":true,"other_workspaces":[],"project":{…}}` |
| `project list` | `{"projects":[{…}],"workspace":"factory"}` |
| `project list --all-workspaces` | `{"projects":[{…}]}` |
| `project info` | `{"managed_worktrees":0,"other_workspaces":[],"project":{…}}` |
| `project edit` | `{"project":{…}}` |
| `project move` | `{"moved":true,"project":{…}}` |
| `project remove` | `{"other_workspaces":[],"project":"forge","removed":true,"workspace":"factory"}` |

`other_workspaces` holds the ids of the other Workspaces that link the Project, such as `["lab"]`.

### Project Links across Workspaces

```sh
forge-workspaces project list --all-workspaces
```

It lists every Project Link on this machine, from any folder, with a Workspace column:

```text
PROJECT      WORKSPACE  REPOSITORY   SETUP HOOK  FACTS
forge        factory    forge        no
forge        lab        tools/forge  yes
life-engine  factory    life-engine  yes
```

- It only reads, and is the one command that shows another Workspace's Projects from inside a root.
  With `--workspace` it is refused with `usage`.
- `project add`, `project info` and `project remove` name the other Workspaces that link the Project,
  if there are any.
- `project remove` says when it removed the last Project Link. forge-workspaces then no longer
  knows the Project.

### Choosing the Workspace and Project

Commands that work on a Project take its Project Id, such as `forge`, and only `--workspace <id>`
names a Workspace. A Project Id written `factory/forge` is refused with `invalid-id`. The CLI sends
the current directory, with links resolved, and the daemon finds the Workspace Root that holds it:

- Inside a root, a Project Id means that Workspace's Project Link. `--workspace` naming another
  Workspace is refused with `other-workspace`, so an agent in one Workspace can't reach into
  another. A Project it doesn't link is `unknown-project`, whatever other Workspaces link.
- Outside every root, a command that names a Project uses `--workspace` if given, else the only
  Workspace that links the Project. When several link it, it is refused with `ambiguous-workspace`,
  which lists them: choose one with `--workspace`. When none does, it is refused with
  `unknown-project`.
- Outside every root, `project add` and commands that name no Project, such as `project list`, need
  the Workspace named, else they are refused with `no-workspace`.
- `project list --all-workspaces` takes no Workspace, inside a root or outside.
- `workspace` and `daemon` commands, and `here`, ignore `--workspace`.

```sh
cd /tmp
forge-workspaces project info forge
forge-workspaces project info forge --workspace factory
forge-workspaces project list --workspace factory
forge-workspaces worktree list --workspace factory --project forge
```

### Where am I

```sh
forge-workspaces here
forge-workspaces here --json
```

`here` reports the Workspace Id and root of the current directory. Inside a Managed Worktree it adds
its Project and the worktree's Worktree Id, path, state and branch. Elsewhere it adds the Project
whose Repository holds the directory, the deepest one if Repositories are nested. In the Worktree
Root outside every Managed Worktree, and in a root outside every Project, it reports only the
Workspace. Outside every root it fails with `not-in-workspace`. Every answer also names the
Workspace's Source Repository, the Repository whose top level holds the Root Link List (see
[Root Links](#root-links)), on a line `source repository <project id> (<repository>)`, or
`source repository none` when it has none. To find it, `here` reads the Workspace's Projects on
every call, even inside a Managed Worktree, so a failure to read them from the store fails `here`.
With `--json`:

```json
{"workspace":{"id":"factory","root":"/home/me/work/factory","source_repository":{"id":"factory-workspace","repository":"workspace","repository_path":"/home/me/work/factory/workspace"}},"project":{"id":"forge","repository":"forge","repository_path":"/home/me/work/factory/forge"},"worktree":{"id":"t1","path":"/home/me/work/factory/.forge-workspaces/forge/t1","state":"ready","branch":"t1"}}
```

`source_repository` has the same fields as `project`. It is `null` when no Project's Repository
holds a Root Link List, or when more than one does; `here` doesn't fail then, unlike the
`root-link` commands. `project` and `worktree` are left out when there is none. `branch` is `null`
when the worktree's HEAD is detached. A skill can find an agent's Task from the Worktree Id when it
used the Record Identifier as Worktree Id; forge-workspaces gives the Worktree Id no meaning of its
own.

## Managed Worktrees

```sh
forge-workspaces worktree create forge t1 --branch t1 --base main
forge-workspaces worktree create forge t2 --branch feature/existing
forge-workspaces worktree info forge t1
forge-workspaces worktree list
forge-workspaces worktree list --project forge
```

- `create <project> <worktree-id> --branch <branch>` makes a linked worktree of the Project's
  Repository at `<workspace-root>/.forge-workspaces/<project-id>/<worktree-id>`. `--branch` has no
  default. A branch that exists is checked out as it is, and `--base` is then refused with
  `branch-exists`; a new branch needs `--base <rev>` to start from, else `base-required`.
- The daemon writes `.forge-workspaces/.gitignore` holding `*` when it makes the Worktree Root, and
  `create` writes it again when it is missing, so no enclosing repository's `git status` shows the
  Managed Worktrees. Your own `.gitignore` and `.git/info/exclude` are left alone.
- A symbolic link at `.forge-workspaces`, at the Project's folder in it or at the worktree's path, even a
  dangling one, makes the layout `placement-invalid`, and nothing is made or deleted through it.
- A Worktree Id is unique within its Project Link, so `forge t1` can exist in two Workspaces, and it
  can be used again once its Managed Worktree is removed.
- `info`, `list` and `here` read the branch live from the worktree's HEAD. The database keeps
  neither branch nor base. A detached HEAD shows no branch.
- Creates in one daemon run one at a time, so parallel agents never race on a Repository's git
  metadata. Reading commands run alongside them.

`create` is safe to repeat with the same arguments. A Managed Worktree is in one of four states,
which `info`, `list` and `here` show:

- `ready`: a rerun returns it unchanged, without running the Setup Hook, if `--branch` names the
  branch at its HEAD. Another branch gives `branch-mismatch`, and nothing changes.
- `hook-pending`: git made it and its Setup Hook has not yet succeeded. A rerun with the branch at
  its HEAD runs the hook again. Such a rerun accepts `--base`, passed to the hook as
  `FORGE_WORKSPACES_BASE`, so the exact command that left it `hook-pending` can be repeated; a
  rerun on a `ready` worktree refuses `--base` with `branch-exists`.
- `cleanup-required`: a git step failed, and the failure carried git's own text (`git-failed`). A
  rerun deletes what is left at the fixed path, unless git has it locked, and git's registration of
  it, then makes it again.
- `creating`: the daemon stopped while making it. A rerun repairs it as for `cleanup-required`.

Something at the fixed path that no Managed Worktree of the database owns is refused with
`worktree-path-occupied`, even on a first `create`: git never makes a worktree over content it does
not know, and nothing there is deleted. See `recover` below to adopt a linked worktree found there.

With `--json`, `create`, `recover` and `info` answer with the Managed Worktree, and `create` also
says whether this run made it:

```json
{"created":true,"worktree":{"branch":"t1","id":"t1","path":"/home/me/work/factory/.forge-workspaces/forge/t1","project":"forge","safety":{"blockers":[],"facts":["clean","head-in-remote-branch"],"removable":true},"state":"ready","workspace":"factory"}}
```

`list` answers `{"workspace":"factory","worktrees":[…]}` with one such worktree each. `branch` is
`null` for a detached HEAD or a missing checkout.

### Setup Hooks

A Project's Setup Hook prepares each new Managed Worktree, such as with `pnpm install`. It is kept
in the database only, set by `project add --setup-hook` or `project edit`, never read from the
repository.

The CLI that runs `create`, not the daemon, runs it once git has made the worktree:

- with `/bin/sh -c <hook>`, in the new worktree, with no standard input and no timeout;
- in your own environment, so your `PATH` and toolchains are there, plus these variables, which win
  over any of the same name you have:

  | Variable | Value |
  | --- | --- |
  | `FORGE_WORKSPACES_WORKSPACE` | the Workspace Id |
  | `FORGE_WORKSPACES_PROJECT` | the Project Id |
  | `FORGE_WORKSPACES_WORKTREE_ID` | the Worktree Id |
  | `FORGE_WORKSPACES_WORKTREE_PATH` | the Managed Worktree's absolute path |
  | `FORGE_WORKSPACES_REPOSITORY_PATH` | the Repository's absolute path, its main checkout |
  | `FORGE_WORKSPACES_BRANCH` | `--branch` of this run |
  | `FORGE_WORKSPACES_BASE` | `--base` of this run, empty when none was given |

- with its standard output and standard error both copied to the CLI's standard error, so the
  `--json` answer on standard output stays one JSON object.

No old `FORGE_*` hook variable is set. When the hook succeeds, the worktree becomes `ready`. When it
fails, or the CLI dies first, it stays `hook-pending`, and `create` fails with `setup-hook-failed`
and a hint to run it again. Fix the hook with `project edit`, then repeat `create` with the branch
at its HEAD:

```sh
forge-workspaces worktree create forge t1 --branch t1
```

- `create --no-hook` stops at `hook-pending` without running the hook; a later `create` without it
  runs the hook.
- A Project with no Setup Hook goes straight to `ready`. Clearing the hook lets a `hook-pending`
  worktree become `ready` on its next `create`.
- One Worktree Id belongs to one caller. Nothing stops two callers from running the same worktree's
  hook at once, so don't.
- A hook's result depends on who runs `create`, since it runs in that caller's environment.

### Recover a worktree

A linked worktree made by hand at the fixed path, or one whose Managed Worktree was lost from the
database, can be registered again:

```sh
git -C forge worktree add ../.forge-workspaces/forge/t3 -b t3
forge-workspaces worktree recover forge t3
forge-workspaces worktree recover forge t4 --run-hook
```

- `recover` adopts it as `ready` on whatever branch it has, detached or not, without the Setup
  Hook. `--run-hook` runs the hook in it as `create` does, and leaves it `hook-pending` if the hook
  fails. `--run-hook` is refused with `detached-head`, before anything is registered, when its HEAD
  is detached, since no `create` could then name its branch to run the hook again: check out a
  branch in it first, or recover it without `--run-hook`.
- It is refused for a Worktree Id the Project already has (`worktree-exists`), for nothing at the
  path (`path-missing`), for a git worktree of another repository, a repository of its own or a
  registration at another path (`not-a-linked-worktree`, with a `git worktree repair` hint), for
  anything that is no git worktree (`not-a-repository`), for a redirected layout
  (`placement-invalid`) and for a Project whose Repository is missing (`repository-missing`).

### Safety and removal

`info` and `list` show each Managed Worktree's Worktree Safety Assessment, found from git without
fetching:

| Fact | Blocks removal |
| --- | --- |
| `checkout-missing`: nothing is at its path, so nothing can be lost | no |
| `git-metadata-invalid`: what is there is no linked worktree of the Repository, or the Repository is missing | yes |
| `placement-invalid`: a link or a file redirects its layout | yes |
| `clean` | no |
| `dirty`: a change, an untracked file, or a tracked file git was told not to look at | yes |
| `head-in-remote-branch`: its HEAD commit is in some remote-tracking branch | no |
| `head-not-in-remote-branch` | yes |
| `head-containment-unknown`: git can't say, as with an unborn HEAD | yes |

A worktree is removable when none of its facts blocks removal. Nothing checks whether an agent works
in it: a clean, pushed worktree in use is removed without `--force`.

```sh
forge-workspaces worktree remove forge t1
forge-workspaces worktree remove forge t2 --force
git -C forge branch -D t1
```

- Without `--force`, any blocker refuses removal with `unsafe-removal`, naming the blockers. Nothing
  is removed.
- `--force` removes it anyway. If git can't remove it, because its metadata is invalid or the
  Repository is missing, `--force` deletes the folder itself and drops git's registration of that
  one path where the Repository exists. For a `placement-invalid` worktree it removes only the
  registration in the database and touches nothing on disk.
- Neither ever deletes a branch, so delete it with git yourself if you want to, nor anything git has
  locked (`worktree-locked`, even with `--force`).
- A worktree whose checkout is missing is removed without `--force`, with git's registration of it.
- With `--json`, `remove` answers `{"deleted_folder":true,"worktree":{…}}`. Removing it again fails
  with `unknown-worktree`.

### Doctor

```sh
forge-workspaces worktree doctor
forge-workspaces worktree doctor --project forge --json
```

`doctor` reports drift between the database, the Worktree Root and git, and changes nothing. Each
finding has a word, a message and a command to run, and doctor exits 0 whether or not it finds any.
`--project` reports only that Project's, leaving out the Worktree Root's own.

| Word | Found |
| --- | --- |
| `worktree-not-ready` | a Managed Worktree `creating`, `hook-pending` or `cleanup-required`, with the `create` that repairs it |
| `checkout-missing` | nothing at a `ready` or `hook-pending` Managed Worktree's path |
| `git-metadata-invalid` | a `ready` or `hook-pending` Managed Worktree's path holds no linked worktree of the Repository |
| `placement-invalid` | a link or a file redirects the layout |
| `unknown-directory` | a folder in the Worktree Root that no Project or Managed Worktree has, with a `recover` hint |
| `gitignore-missing` | no `.forge-workspaces/.gitignore` |
| `gitignore-altered` | a `.forge-workspaces/.gitignore` holding anything but `*` |
| `repository-missing` | a Project whose Repository is gone |
| `unknown-git-worktree` | a worktree git has registered in the Worktree Root that the database does not |

With `--json` it answers
`{"findings":[{"message":…,"path":…,"project":…,"suggestion":…,"word":…,"worktree":…}],"workspace":"factory"}`,
where `project` is a Project Id, and `project`, `worktree` and `path` are `null` when the finding is
not about one.

For `gitignore-missing`, the suggestion is a shell command that writes the file again, with the
path quoted for the shell:

```sh
printf '*\n' > /home/me/work/factory/.forge-workspaces/.gitignore
```

For `gitignore-altered` it deletes the file first, so that a link there is replaced rather than
written through: `rm -f <path> && printf '*\n' > <path>`.

## Root Links

The files that a Workspace's agent sessions share, such as `AGENTS.md`, skills and harness
settings, live in one Repository, its Source Repository. The Workspace Root only holds Root Links,
symbolic links to them, named by the Root Link List `root-links.json` at the top of the Source
Repository:

```json
{
  "AGENTS.md": "AGENTS.md",
  ".ignore": "root.ignore",
  ".claude/skills": ".claude/skills",
  ".claude/settings.json": ".claude/settings.json"
}
```

Each key is a Root Link's path under the Workspace Root, and each value its target in the Source
Repository. The two may differ, as `.ignore` does.

```sh
forge-workspaces root-link check
forge-workspaces root-link create
forge-workspaces root-link check --workspace factory --json
```

- Both select the Workspace as `project list` does: the one whose root holds the current
  directory, or `--workspace` from outside every root, else `no-workspace`. They take no other
  option.
- The Source Repository is the Repository of the one Project of the Workspace whose top level holds
  `root-links.json`. With none the commands are refused with `no-source-repository`, with several
  with `ambiguous-source-repository`, which names them, and when that Repository holds the list
  but is no longer a git repository with `repository-missing`. A Repository whose folder is gone
  can't be told to hold the list, so it gives `no-source-repository`, whose message names the
  Projects whose Repositories are missing.
- A list that can't be read, isn't valid JSON or isn't a JSON object is refused with
  `invalid-root-link-list`.
- An entry that can never be made is reported as `invalid-entry`, with its reasons in its
  message, at most one for its root path and one for its target: either path is absolute, empty,
  holds a NUL character or leads outside its folder (a `..` that stays inside is fine); its
  target isn't a string, doesn't exist, or leads outside the Source Repository once
  its links are followed; its root path repeats an earlier entry's or lies inside another's; or
  its root path is or lies inside the Source Repository, the Repository of any other Project of
  the Workspace, or the Worktree Root. Root paths are compared ignoring case, as macOS disks do,
  so that a list is valid on every machine or on none; names that only look alike, such as `a`
  and `ab`, are fine. A key repeated exactly counts as a repeat too. Its `path` is the Root
  Link's path, or the list's own when that path can't be used. A target that can't be followed,
  such as one in a folder that can't be entered, is reported as `cannot-inspect` instead, since
  whether it can be linked to is unknown. Either way the entry isn't made, and folders used only
  by such entries aren't searched for Leftovers.
- `check` changes nothing, and exits 0 whether or not it finds anything. Agents may run it freely.
- `create` makes the missing Root Links, each written relative to the folder it is in, and makes
  missing parent folders as real folders, so that a harness can keep local settings in `.claude`.
  It replaces and removes nothing, and running it again when all is right changes nothing. It
  changes the root under every session that runs there, so agents run it only when the user asks.
- A link already at a Root Link's path counts as correct when it names the listed target, written
  relative or absolute. Links in the folders on its way are followed, so one written through a
  linked folder still names the target; but a link that only reaches the target through another
  link at its end is in the way. One whose destination can't be resolved, other than because it
  is missing or a loop, is reported as `cannot-inspect`, since whether it is correct is unknown.
- When `invalid-entry`, `in-the-way`, `parent-not-folder`, or a `cannot-inspect` about an entry,
  a folder above its root path or its target, is found, `create` writes nothing at all, not even
  parent folders, and refuses with `root-links-blocked`, naming every problem; run
  `root-link check --json` for the list. There is no `--force`: move what is in the way yourself.
- A link the list doesn't name that leads into the Source Repository, such as a Root Link dropped
  from the list, is a Leftover. Leftovers are searched for at the root and in each real parent
  folder the list uses, not in deeper folders or in folders the list no longer uses. `check`
  reports each one as `leftover`, and `create` lists them in its `leftovers`. Neither removes
  them, and they never stop `create`: delete the ones you don't need yourself. A folder that
  can't be searched for them is reported as `cannot-inspect`, and so is an unlisted link in it
  that can't be followed, since whether it is a Leftover is unknown; the rest of that folder is
  still searched, and neither stops `create`. An unlisted link round a loop leads nowhere, so it
  is no Leftover and isn't mentioned.
- Any other file, folder or link the list doesn't name is kept and not mentioned.
- `check` also follows each Tracked Link, a link git tracks in the Source Repository, since one
  that works here may break in another clone, such as a skill link `npx skills` made from the
  wrong folder. It reports one that leads outside the Source Repository at any step, even one that
  comes back through a Root Link, as `tracked-link-outside`; else one that leads to nothing as
  `tracked-link-broken`; else one that is absolute, or goes through an absolute link, as
  `tracked-link-absolute`. Correct relative links, and links git doesn't track, aren't mentioned.
  When git can't list them, it reports `cannot-inspect` about the Source Repository, with the
  error, and everything else as usual. When the Source Repository's real path can't be found, it
  reports one `cannot-inspect` about the Source Repository instead of its Leftovers and Tracked
  Links, and one about each entry's target, which can't be followed either; so `create` is
  refused with `root-links-blocked`. A Tracked Link it can't look at or follow is reported as
  `cannot-inspect` too, about that link.
  `create` doesn't look at Tracked Links, so they never stop it. It follows them as they are in
  the working tree, so commit a fix, and don't leave one changed locally, before trusting it.
- If writing itself fails partway, `create` stops and says what it made and what it didn't; run it
  again once the cause is fixed to finish.
- The daemon looks at the root and makes the Root Links; `create` waits for any worktree `create`
  or `move` to finish first.

| Word | Found |
| --- | --- |
| `root-link-missing` | nothing at a Root Link's path |
| `in-the-way` | a real file, a real folder, or a link to anything but the listed target at a Root Link's path |
| `parent-not-folder` | a parent of a Root Link's path is a link or a file, not a real folder |
| `invalid-entry` | an entry of the Root Link List can never be made; the message gives every reason |
| `cannot-inspect` | a folder above a Root Link's path can't be entered, so nothing below it is called missing, the Root Link's path itself can't be looked at, a listed target can't be followed, a folder can't be searched for Leftovers or a link in it can't be followed, the Source Repository can't be resolved or git can't list its Tracked Links, or a Tracked Link can't be looked at or followed; the message names it and gives the system's or git's error |
| `leftover` | a link the list doesn't name, at the root or in a real parent folder the list uses, leads into the Source Repository; it is kept |
| `tracked-link-outside` | a Tracked Link leads outside the Source Repository at some step, even if it comes back; `path` is the link's |
| `tracked-link-broken` | a Tracked Link leads to nothing, or round a loop of links |
| `tracked-link-absolute` | a Tracked Link is absolute, or goes through an absolute link, and stays inside the Source Repository: it breaks in a clone elsewhere |

With `--json`, `check` answers `{"findings":[{"message":…,"path":…,"word":…}],"workspace":"factory"}`,
where `path` is absolute, and `create` answers
`{"leftovers":[{"message":…,"path":…,"word":"leftover"}],"made":["/home/me/work/factory/AGENTS.md"]}`,
with the absolute path of each Root Link it made. Its `leftovers` are findings as `check` gives
them: each Leftover it saw and kept, and a `cannot-inspect` for each folder it couldn't search for
them, and each unlisted link it couldn't follow. With a list of no entries, nothing blocks it when
the Source Repository can't be resolved, and its `leftovers` hold one `cannot-inspect` about that.

## Output and failures

Every command takes `--json`, before or after the command's own arguments.

- A success prints one JSON object on standard output, shaped as in the sections above.
- A failure prints `forge-workspaces: <word>: <message>` on standard error, sometimes followed by a
  `hint:` line naming a command to run. With `--json` it also prints
  `{"error":{"message":"…","word":"<word>"}}` on standard output.
- Setup Hook output goes to standard error only.

Exit codes: 0 for success, 1 for a refusal, 2 for `usage`, 6 when the daemon can't be used, 7 for
`unknown`, and 8 only from `daemon run`, when a restart can't help.

The failure words are stable, and skills may test for them:

| Word | Exit | Meaning |
| --- | --- | --- |
| `refused` | 1 | another rule refused it, such as a daemon running during `contract restore` |
| `usage` | 2 | the arguments are not a command, `--workspace` is given with `--all-workspaces`, or `FORGE_WORKSPACES_LOG` is no level |
| `invalid-id` | 1 | an id breaks the id rule, as a Project Id written `factory/forge` does |
| `invalid-path` | 1 | a path can't be carried as text |
| `workspace-exists` | 1 | the Workspace Id is registered with another root |
| `root-missing` | 1 | the root does not exist |
| `root-not-directory` | 1 | the root is no directory |
| `root-overlap` | 1 | the root is inside another Workspace's root, or holds one |
| `root-in-worktree-root` | 1 | the root is inside a Worktree Root |
| `no-workspace` | 1 | outside every root, and `project add` or a command that names no Project was given no Workspace |
| `ambiguous-workspace` | 1 | outside every root, no Workspace was named, and several link the Project |
| `other-workspace` | 1 | inside a root, `--workspace` names another Workspace |
| `not-in-workspace` | 1 | `here` outside every root |
| `unknown-workspace` | 1 | no Workspace has this id |
| `unknown-project` | 1 | the Workspace links no Project with this id, or, outside every root with none named, no Workspace does |
| `project-exists` | 1 | the Workspace has the Project with another Repository or Setup Hook |
| `repository-registered` | 1 | the Repository is already another Project of the Workspace |
| `path-missing` | 1 | the path does not exist |
| `repository-outside-root` | 1 | the Repository resolves outside the Workspace Root |
| `repository-in-worktree-root` | 1 | the Repository is inside the Worktree Root |
| `not-a-repository` | 1 | the path is no git repository |
| `not-repository-top-level` | 1 | the path is below a repository's top level |
| `linked-worktree` | 1 | the path is a linked worktree, not a main worktree |
| `bare-repository` | 1 | the path is a bare repository |
| `invalid-setup-hook` | 1 | the Setup Hook is empty |
| `repository-missing` | 1 | the Project's Repository is no longer at its path |
| `unknown-worktree` | 1 | the Project has no Managed Worktree with this Worktree Id |
| `invalid-branch` | 1 | git allows no branch of this name, it starts with `-`, or git would expand it, as `@{-1}` |
| `invalid-base` | 1 | the base starts with `-`, so it can't be a revision |
| `branch-exists` | 1 | `--base` given for a branch that exists |
| `base-required` | 1 | a new branch without `--base` |
| `branch-mismatch` | 1 | the Managed Worktree has another branch at its HEAD |
| `placement-invalid` | 1 | a link or a file redirects the layout |
| `worktree-path-occupied` | 1 | something that is no Managed Worktree is at the fixed path |
| `worktree-exists` | 1 | `recover` of a Worktree Id the Project already has |
| `detached-head` | 1 | `recover --run-hook` of a worktree whose HEAD is detached |
| `not-a-linked-worktree` | 1 | `recover` of a git worktree that is no linked worktree of the Repository at that path |
| `managed-worktrees-exist` | 1 | a `move` or `remove` while Managed Worktrees remain, which it lists |
| `git-failed` | 1 | a git command failed; the message holds git's text |
| `setup-hook-failed` | 1 | the Setup Hook failed, and the worktree stays `hook-pending` |
| `unsafe-removal` | 1 | `remove` without `--force` of a worktree with blockers |
| `worktree-locked` | 1 | git has the worktree locked, so nothing is deleted |
| `no-source-repository` | 1 | no Project of the Workspace has a `root-links.json` at its Repository's top level |
| `ambiguous-source-repository` | 1 | several Projects of the Workspace have a `root-links.json`, which it names |
| `invalid-root-link-list` | 1 | the Root Link List can't be read, isn't valid JSON or isn't a JSON object |
| `root-links-blocked` | 1 | `root-link create` found a problem that stops it and wrote nothing; the message names every problem |
| `daemon-unavailable` | 6 | no daemon could be reached, or it closed the connection before answering |
| `version-mismatch` | 6 | the CLI and the daemon speak different protocols |
| `storage-error` | 6 | the daemon could not use its database, such as on a full disk |
| `unsupported` | 6 | not on this platform |
| `unknown` | 7 | anything else |
| `migration-failed` | 8 | `daemon run`: the database could not be moved to its schema |
| `store-refused` | 8 | `daemon run`: the database is not one it may use; see [Restore a backup](#restore-a-backup) |

When no daemon answers, every command retries for 5 s, then fails with `daemon-unavailable` and
exit 6. The message says `no socket` when there is no `workspaces.sock`, and `stale socket` when the
daemon that made it no longer runs, and asks the Operator to run `forgeup start workspaces`. The CLI
never starts the daemon or opens the database itself.

Only reaching the daemon is retried. Once the daemon has a request, the CLI waits for its answer as
long as it takes, such as a `create` queued behind others or a slow `git worktree add`, and never
sends it again. If the daemon closes the connection before answering, the command fails with
`daemon-unavailable` saying the operation may have completed: check with `forgeup status` and
`worktree info` before running it again.

## Upgrade

In a clean checkout of `main`:

```sh
git pull --ff-only
cargo build --release --locked -p forge-workspaces
forgeup install target/release/forge-workspaces
forgeup pin workspaces 0.1.0+3333333
forgeup restart workspaces
```

- The pin replaced becomes the one that `forgeup rollback workspaces` returns to.
- `forge-workspaces daemon status` then shows whether the daemon has the commit of this binary.
- Between the pin and the restart, commands run the new build against the old daemon, and fail with
  `version-mismatch` if the protocol numbers differ.
- A newer daemon moves an older database to its schema at start, forward only, after a checked copy
  in `backups/`. forge-workspaces never deletes a backup.
- Managed Worktrees and their folders are untouched by an upgrade.

### From Slugs to Project Ids

Up to protocol 1, a Project was a Slug in one Workspace, named `factory/forge` from outside. From
protocol 2 it is a Project Id, the same in every Workspace. Each Slug becomes the Project Id with the
same text, and nothing is migrated: Project Links and Managed Worktrees carry on as they are, and
`forgeup rollback workspaces` loses nothing.

So a Slug that two Workspaces have becomes one Project linked in both, without a warning. Look for
repeated Slugs before you upgrade, with the old build, by listing each Workspace's Projects from
outside every root:

```sh
cd /tmp
forge-workspaces workspace list
forge-workspaces project list --workspace factory
forge-workspaces project list --workspace lab
```

- If both are the same Project, leave them.
- If they are two different Projects, separate them, before or after the upgrade: in one Workspace,
  remove the Project's Managed Worktrees, then the Project, and add its Repository again under a new
  id. `project info` shows its Repository and the Setup Hook to give again.

```sh
cd /home/me/work/lab
forge-workspaces project info engine
forge-workspaces worktree list --project engine
forge-workspaces worktree remove engine t1
forge-workspaces project remove engine
forge-workspaces project add lab-engine engine --setup-hook 'cargo fetch'
```

Setup Hooks that read `FORGE_WORKSPACES_SLUG` must read `FORGE_WORKSPACES_PROJECT` instead, which now
holds the Project Id. Anything that reads `reference` or `slug` from the JSON reads `id`, or `project`
of a Managed Worktree.

## Stop and remove

```sh
forgeup stop workspaces
forgeup start workspaces
```

While it is stopped, commands fail after 5 s with `daemon-unavailable` and exit code 6. Registrations
stay. A stopped daemon does not start again at login.

To remove it, stop and unpin it, then remove each build that `forgeup list` shows:

```sh
forgeup stop workspaces
forgeup unpin workspaces
forgeup list
forgeup remove workspaces 0.1.0+3333333
```

Then remove what you want of the rest: a `FORGE_WORKSPACES_LOG` line in
`~/.config/environment.d/forge.conf`, and the directory, which holds every registration and its
backups. A later `pin` picks that directory up again. Managed Worktrees stay on disk as ordinary
linked worktrees; remove them with `git worktree remove` if you want them gone.

## Standalone

forge-workspaces needs no forgeup. Run the daemon in the foreground under a supervisor of your own,
such as a systemd user service you write:

```sh
cargo install --locked --path crates/workspaces --root ~/.local
forge-workspaces daemon run --dir ~/.local/share/forge-workspaces
```

- `daemon run` needs no environment. Without `--dir`, it uses `FORGE_WORKSPACES_DIR` if that is set
  and not empty, else `~/.local/share/forge-workspaces`. `XDG_DATA_HOME` is ignored. It makes the
  directory, at mode 0700, if it is missing.
- Every other command finds the daemon's socket in that same directory, so set
  `FORGE_WORKSPACES_DIR` for them when the daemon has another `--dir`.
- `FORGE_WORKSPACES_LOG` sets the log level, as above. The log goes to standard error.
- The daemon runs `git` from its own `PATH`, so a supervisor must give it one with git on it.
- SIGTERM or SIGINT stops it, with exit 0.
- Exit 8 means another start cannot help: a migration failed (`migration-failed`), or the database
  was refused (`store-refused`), as in [Restore a backup](#restore-a-backup). Do not restart it
  then. Any other failure, such as a second daemon on the same directory, may pass.
- `FORGE_WORKSPACES_DIR` is the only variable that selects where forge-workspaces keeps its files;
  `FORGE_WORKSPACES_LOG` only sets the daemon's log level. The other `FORGE_WORKSPACES_*`
  variables, those of a Setup Hook, are set for the hook, never read.

Upgrades and rollbacks are then yours: stop the daemon, put the other binary in place, run
`forge-workspaces contract restore --dir ~/.local/share/forge-workspaces` with it when going back,
and start it again.

## Back up

Only a migration makes a backup by itself, named `schema-`, the schema the database had and the
time. To make one by hand, stop the daemon, look for a `workspaces.sqlite3-journal`, and copy the
database:

```sh
forgeup stop workspaces
cd ~/.local/share/forge/profiles/default/workspaces
ls
cp workspaces.sqlite3 backups/by-hand-2026-12-01.sqlite3
forgeup start workspaces
```

If that journal exists, a transaction was interrupted and the database alone is not whole. Start the
daemon, which undoes that transaction, and begin again. A lost disk loses the backups on it, so copy
them elsewhere too. The database holds only registrations; the Repositories and Managed Worktrees
are your folders, backed up however you back up the rest.

## Restore a backup

The daemon refuses to start, and leaves everything untouched, when `workspaces.sqlite3` is damaged,
not a workspaces database, has a write-ahead log, is of an unknown or newer schema, or is missing
while backups or a journal of it exist. It then exits with code 8, as after a failed migration, and
forgeup does not start it again. Find out which it was:

```sh
forgeup logs workspaces --lines 20
```

Restoring is not always the answer:

- A database of a newer schema needs the newer binary: see [Upgrade](#upgrade). To go back
  instead, see [Roll back](#roll-back).
- A failed migration left the database unchanged. The previous build still runs on it, so roll back
  without restoring.

Restoring loses every registration made since the backup. Put the present database in
`set-aside/`, with its journal if it has one, and copy your backup into its place:

```sh
forgeup stop workspaces
cd ~/.local/share/forge/profiles/default/workspaces
ls . backups set-aside
mkdir -p -m 700 set-aside
mv workspaces.sqlite3 set-aside/by-hand-2026-12-01.sqlite3
mv workspaces.sqlite3-journal set-aside/by-hand-2026-12-01.sqlite3-journal
cp backups/by-hand-2026-12-01.sqlite3 workspaces.sqlite3
forgeup start workspaces
forge-workspaces daemon status
```

- Try both `mv` commands, even if the database is missing: a journal that stayed could be applied to
  the restored database. Each fails harmlessly if its file does not exist.
- The daemon never reads `set-aside/`, and nothing in it counts as a backup or a journal. Use a name
  there that is not taken.
- A backup of an older schema is migrated at start, after another backup.
- Workspaces, Projects and Managed Worktrees registered since the backup are gone from the database,
  though their folders stay on disk. Register them again: `forge-workspaces worktree doctor` lists
  the folders in a Worktree Root that the database no longer has, with the `recover` that adopts
  each.

To start with an empty database instead, put `workspaces.sqlite3` and its journal in `set-aside/`,
and everything in `backups/` too, since no new database is made while backups exist.

## Roll back

To go back to the build pinned before the last `pin`:

```sh
forgeup rollback workspaces
```

It stops the daemon and has the previous build run its `contract restore`. That does nothing if the
database has a schema the previous build can open. If the database is newer, it moves the database
to `set-aside/`, named `schema-`, its schema and the time, and copies the newest backup in
`backups/` that the previous build can open into its place. The backup stays. Without such a backup
it changes nothing and the rollback fails. Then the previous build is pinned and started again.

Rolling back **across a migration** therefore loses every registration since it. The set-aside
database keeps them, but only a build of its schema can open it.

To go back further, install and pin the older build, here of commit `1111111`, and restore with it
before it starts:

```sh
git switch --detach 1111111
cargo build --release --locked -p forge-workspaces
forgeup install target/release/forge-workspaces
forgeup pin workspaces 0.1.0+1111111
forgeup stop workspaces
forge-workspaces contract restore --dir ~/.local/share/forge/profiles/default/workspaces
forgeup start workspaces
```

`contract restore` refuses while the daemon runs, and prints one line: what it found, or which
backup it used and where the database went. With `--json` it prints the same as an object, such as
`{"found":"openable","restored":false,"schema":1}`. `forge-workspaces contract identity` prints a
build's name, version, commit and Tool Contract as JSON, which forgeup reads on `install`.

If a restore is interrupted after it set the database aside and before the backup was in place,
there is no `workspaces.sqlite3` while backups exist, so the daemon refuses with exit 8. Finish by
hand: delete any `workspaces.sqlite3.new`, then copy the backup the restore chose, the newest
`schema-` one the build can open, to `workspaces.sqlite3`, or move the set-aside database back.

## Accepted limits

- **Project Ids are matched with other Tools by convention only.** A Project registered in one Tool
  and not another, or under another id, is noticed by neither. Two different Projects given the same
  id are one Project.
- **A Setup Hook runs whatever its Project says, as the caller.** Anyone who can run `project edit`
  chooses what every later `create` runs in an agent's environment.
- **A hook's result depends on the caller's environment**, and two callers running one Worktree
  Id's hook at once are not stopped.
- **No fetch.** `head-in-remote-branch` is as fresh as the Repository's remote-tracking branches.
- **Nothing knows whether a worktree is in use.** A clean, pushed worktree is removed even while an
  agent works in it.
- **A rollback across a migration loses every registration since it. Losing the disk loses them
  all.** The folders themselves are untouched by either.
- Linux only. forgeup does not run elsewhere, and on other platforms the program reports
  `unsupported`.
