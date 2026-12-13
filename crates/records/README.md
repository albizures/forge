# forge-records

For the Operator: the person who runs forge-records on a machine, and for whoever writes the agents'
instructions for it. Terms are in its [glossary](CONTEXT.md); why it is one local daemon behind an
owner-only socket is in [ADR-0015](docs/adr/0015-one-local-daemon-over-an-owner-only-unix-socket.md),
and why Workspaces are ids and Projects have no folders is in
[ADR-0016](docs/adr/0016-workspaces-are-ids-and-projects-have-no-folders.md).

forge-records tracks work from planning to completion. Each Workspace holds Records: Specs, Tasks,
Wayfinders, Grillings, Initiatives and generic Records, with their Relationships, Comments, Checks,
Findings and Update Log, and the Projects they are scoped to. It is a Tool of the Forge family,
named `records`, and its program is `forge-records`. It depends on no other Tool and on no part of
Forge but the [Tool Contract](../../docs/tool-contract.md). Workspace Ids and Project References
mean the same in forge-workspaces only because you register them alike
([ADR-0005](../../docs/adr/0005-workspace-ids-and-project-references-match-by-convention.md)).

The daemon is `forge-records daemon run`, kept running by forgeup or by a supervisor of your own.
No other command starts it. It alone opens the database; the CLI is its client. It never starts
work, runs no git and touches no folder outside its own directory: a Record says what is to be
done, and a Checkout says where.

Everything is kept in one directory: the socket `records.sock`, the lock `records.lock`, the
database `records.sqlite3`, `backups/` and `set-aside/`. Under forgeup it is the Profile's, by
default `~/.local/share/forge/profiles/default/records/`. The examples below use that one; for
another Profile or Forge Home, use its `profiles/<profile>/records/`.

Agents learn the commands from `forge-records --help`, and `forge-records help --all` prints the
whole command tree at once.

## Install

Set up forgeup once, as in the [README](../../README.md#tool-manager-forgeup). Then, from a clean
checkout of `main` of the Forge repository, with the Rust version in `rust-toolchain.toml`:

```sh
git status --short --branch
cargo build --release --locked -p forge-records
forgeup install target/release/forge-records
forgeup pin records 0.1.0+2222222
forgeup start records
forge-records daemon status
```

- The first command must show `main` and no changed files. The binary records its commit, and a
  build with changed files is installed as a dirty one.
- `install` prints the build's key. Pin that key, or any unique prefix of it, here `0.1.0+2222222`.
- `start` returns once the daemon answers with the pinned build. It starts again at login.
- `forge-records` is forgeup's Tool Shim: it runs the pinned build against the Profile's directory.
  `forge-records daemon status` shows the build of the command and of the daemon, its uptime and
  directory, or why none is reached. `forgeup status` shows the same for every Tool.

The log goes to the service manager, and holds the daemon's start, stop, build and failures, never
Record Bodies:

```sh
forgeup logs records
```

`FORGE_RECORDS_LOG` sets how much is logged: `off`, `error`, `warn`, `info` (the default), `debug`
or `trace`. Any other value stops the daemon at start with `usage`. Under forgeup, add it to
`~/.config/environment.d/forge.conf`, where forgeup's setup puts the service manager's `PATH`:

```ini
FORGE_RECORDS_LOG=debug
```

Then have the service manager read that file again, and restart the daemon:

```sh
systemctl --user daemon-reload
forgeup restart records
```

## Workspaces

A Workspace is a Workspace Id and nothing else. It partitions Records: nothing links Records or
Projects of two Workspaces.

```sh
forge-records workspace add factory
forge-records workspace list
forge-records workspace remove factory
```

- Workspace Ids and Slugs follow one rule: 1 to 64 ASCII letters, digits, `-` and `_`, starting
  with a letter or digit. An id never changes, and a Workspace has no other name.
- Adding an id that is registered already changes nothing and answers `added: false`, so a resend
  is safe. A Workspace is its id alone, so there are no other facts to differ. Removing an unknown
  id is still refused with `unknown-workspace`: a remove cannot tell a resend from a typo.
- `workspace remove` removes the Workspace's Projects with it, and is refused with
  `workspace-in-use` while any Record belongs to it. Records are never deleted, so a Workspace that
  ever held one stays. Removing touches no file and no marker.

With `--json`, `workspace add` answers `{"id":"factory","added":true}` (`false` on a repeat), `workspace list`
`{"workspaces":[{"id":"factory"}]}` and `workspace remove` `{"id":"factory","removed":true}`.

### The Workspace Marker

A folder is linked to a Workspace by a Workspace Marker: a file named `.forge-records` that holds
only `workspace = "factory"`. Commands run in that folder, or below it, work in that Workspace.

```sh
cd /home/me/work/factory
forge-records workspace link factory
forge-records workspace link factory /home/me/work/factory-notes
forge-records workspace unlink /home/me/work/factory-notes
forge-records here
```

- `workspace link <id> [<dir>]` writes the marker into the directory, the current one by default.
  The Workspace must be registered. Linking a folder to the Workspace it already names changes
  nothing and succeeds (`"written":false`). A marker for another Workspace there is refused with
  `marker-exists`, and one in a folder above with `marker-above`: markers never nest.
- `workspace unlink [<dir>]` deletes the marker in that directory, and only there, or fails with
  `no-marker`.
- The marker holds no path and no machine's facts, so it may be committed and serves every clone
  and machine. It is found where it lies, so moving the folder carries it along.
- A marker that is not exactly `workspace = "<id>"`, or any other entry named `.forge-records`, is
  `marker-invalid`: replace it with `workspace unlink` and `workspace link`.

With `--json`, `link` answers
`{"marker":"/home/me/work/factory/.forge-records","workspace":"factory","written":true}` and
`unlink` `{"marker":"/home/me/work/factory/.forge-records","removed":true}`.

### Choosing the Workspace

Every command that works in a Workspace chooses it in the CLI, before it calls the daemon:

1. `--workspace <id>`, given before or after the command's own arguments;
2. else the Workspace of a Project Reference, `factory/forge`, given as a `--project`;
3. else the nearest Workspace Marker at or above the current directory, with links resolved.

A `--workspace` and a Project Reference that name different Workspaces are refused with
`workspace-conflict`. A marker always gives way to either. With none of the three, the command is
refused with `workspace-selection-required` and a hint to run `workspace link`. A Record's id alone
never selects a Workspace, so outside every linked folder `record show 42` needs `--workspace`.
Choosing a Workspace is routing, not authentication: any caller can name any one.

```sh
cd /tmp
forge-records record show 42 --workspace factory
forge-records record list --project factory/forge
```

`here` shows the selected Workspace, where it was chosen from, and its Projects. With `--json`:

```json
{"projects":[{"reference":"factory/forge","workspace":"factory","slug":"forge","remote_url":"git@github.com:albizures/forge.git"}],"source":{"kind":"marker","path":"/home/me/work/factory/.forge-records"},"workspace":"factory"}
```

`source.kind` is `marker`, with the marker's path, `--workspace` or `project-reference`.

## Projects

A Project is a Slug in one Workspace, with an optional Remote URL. It has no folder, and Records
never finds a Project from the current directory: a command names it, by its Slug in the selected
Workspace or by its Project Reference `<workspace>/<slug>`.

```sh
forge-records project add forge --remote-url git@github.com:albizures/forge.git
forge-records project add life-engine
forge-records project list
forge-records project edit forge --remote-url https://github.com/albizures/forge.git
forge-records project edit factory/life-engine --clear-remote-url
forge-records project remove life-engine
```

- Slugs are unique in a Workspace and never change. Adding a Slug that is registered already with
  the same Remote URL (compared exactly, as typed; none equals none) changes nothing and answers
  `added: false`, so a resend is safe. Adding it with another Remote URL is refused with
  `project-exists`; use `project edit` to change one. Removing an unknown Project is still refused
  with `project-not-found`.
- The Remote URL is a label for the repository, stored as typed. Records never checks it against
  git, and two Projects may share one.
- `project remove` is refused with `project-in-use` while any Record has the Project in its Project
  Scope, which never changes.

With `--json`, `project add` answers with the Project and `added` (`false` on a repeat),
`project edit` with the Project alone, and `project list` with `{"projects":[…]}`:

```json
{"reference":"factory/forge","workspace":"factory","slug":"forge","remote_url":"git@github.com:albizures/forge.git","added":true}
```

The same `factory/forge` names the Project in forge-workspaces when you register it there alike.

## Records

A Record has a numeric id, unique in the database, a nonblank Markdown Body, and a Workspace, Record
Type and Project Scope that never change. It is Open, In Progress or Done.

### Open work

```sh
forge-records spec open --body 'Deliver the capability' --project forge
forge-records task under-spec --body 'Implement the capability' --spec 42
forge-records task open --body 'Standalone fix' --project forge
forge-records task open --body 'Projectless research' --no-projects
forge-records wayfinder open --body 'Discover the route' --project forge --project life-engine
forge-records task under-wayfinder --body 'Explore options' --wayfinder 43 --project forge
forge-records grilling open --body 'Choose the route' --wayfinder 43
forge-records initiative open --body 'Coordinate delivery' --project forge --project life-engine
forge-records record open --body 'Cross-project investigation' --project forge --project life-engine
forge-records record open --body 'Workspace research' --no-projects
forge-records task open --body - --project forge --generated-by 41
```

- A Spec has exactly one Project. A Task under a Spec takes the Spec's.
- `task open`, `wayfinder open`, `initiative open` and `record open` need either `--project` or
  `--no-projects`, never both, and fail with `usage` without: a Project Scope never changes, so a
  forgotten flag would leave the Record Projectless for good. Where forge-workspaces is in use,
  `forge-workspaces here` shows which Project the current folder belongs to.
- A standalone Task has at most one Project. Wayfinders, Initiatives and generic Records take
  `--project` as often as needed.
- A Task under a Wayfinder selects one of its Projects, inferred when it has only one; a
  Projectless Wayfinder's Task is Projectless. A Grilling inherits its Wayfinder's whole scope, or
  selects a nonempty part of it with `--project`.
- `--body -` reads the Body from standard input. `--generated-by` records where the Record came
  from, and may be repeated.
- Research, prototypes and reviews are Tasks too; say which in the Body.

With `--json`, opening, `record show` and the lifecycle commands answer with the Record:

```json
{"workspace_id":"factory","id":44,"record_type":"task","body":"Standalone fix","project_scope":{"project_slugs":["factory/forge"]},"status":"open","completion_resolution":null,"relationships":[],"checkout":null}
```

`record show` adds the number of open Findings and the current verdict per Check name
(`open_findings` and `checks`).

### Read and change

```sh
forge-records record show 44
forge-records record list --project forge --status open --type task
forge-records record list --no-projects
forge-records record edit 44 --body 'Standalone fix, with a test'
forge-records record comment 44 --message 'Reproduced on main' --author operator
forge-records record comments 44
forge-records record updates 44
```

- `record list` lists the selected Workspace's Records, newest first. `--project` keeps those
  whose Project Scope includes one Project, and `--no-projects` the Projectless ones; with
  neither, both are listed. An unregistered Project is refused with `project-not-found`, so that a
  typo never reads as no work. `--status` takes `open`,
  `in-progress` or `done`; `--type` takes `generic`, `spec`, `task`, `wayfinder`, `grilling` or
  `initiative`.
- A Body can be edited until the Record is Done, and again after it is reopened.
- Comments never change. `record updates` is the Update Log, which Records writes itself: every
  change to a Record, newest first.

### Relationships

```sh
forge-records record relate 45 --kind waits-for --to 44
forge-records record unrelate 45 --kind waits-for --to 44
forge-records record relate 46 --kind generated-by --to 41
forge-records record relate 47 --kind child-of --to 46
forge-records record relate 42 --kind initiative --to 40
forge-records record unrelate 42 --kind initiative --to 40
```

- `waits-for` points from the waiting Record to its prerequisite, and is the only prerequisite
  link. It joins Tasks to Tasks and Specs to Specs, across Projects too, and a Task to a Grilling
  that holds its Project. It can change only while the waiting Record is Open. Cycles, self-links
  and duplicates are refused.
- `generated-by` records provenance, and orders nothing. It can change only while the generated
  Record is Open.
- `child-of` nests generic Records under a generic Record or a Task of the same scope. A child has
  one parent. A Task's or Grilling's parent is chosen when it is opened, and never changes.
- `initiative` attaches a Spec or Wayfinder to one Initiative. It nests and orders nothing.
- No Relationship crosses Workspaces.

### Lifecycle

```sh
forge-records record start 44
forge-records record done 44 --message 'Implemented and verified'
forge-records record reopen 44 --message 'Reverted; the fix broke the build'
```

Any caller moves any Record; no owner is stored. Only these refuse a move:

- `start`, from Open to In Progress: the Record is not Open (`invalid-status-transition`), a
  Record it waits for is not Done (`dependencies-not-done`), or its parent Spec is Open
  (`parent-spec-open`). An Open Spec is a draft plan; start it to let its Tasks start.
- `done`, from Open or In Progress: a child is not Done (`children-not-done`). From Open it needs a
  nonblank `--message`, the Completion Resolution (`resolution-required`).
- `reopen`, from In Progress or Done to Open: it needs a nonblank `--message`, and a Done Record
  whose parent is Done stays Done (`parent-done`). The Update Log keeps the message and the
  Completion Resolution it cleared.

A Done Spec takes no new Tasks (`spec-done`), though its unfinished Tasks can still start.

### Checks and Findings

Checks and Findings are notes on any Record, at any status. They never refuse or change a move.

```sh
forge-records record check add 44 --name Review --verdict fail --message 'Breaks on empty input' --author reviewer
forge-records record check add 44 --name review --verdict pass --message 'Fixed in 1a2b3c4'
forge-records record check list 44
forge-records record check delete 7
forge-records record finding raise 44 --message 'Breaks on empty input' --author reviewer
forge-records record finding resolve 3 --message 'Fixed in 1a2b3c4'
forge-records record finding reopen 3 --message 'Still breaks on whitespace'
forge-records record finding list 44 --open
```

- A Check is a name, a `pass` or `fail` verdict, a text, an optional author and a time, and never
  changes. To check again, add another of the same name. Names are compared trimmed and ignoring
  case, and the newest Check of a name is the current one. Deleting a Check added by mistake makes
  the one before it current again; its id is never used again.
- A Finding is one problem, Open or Resolved. Resolving and reopening each need a text, and are
  kept with it. Findings are never edited or deleted.
- `done` succeeds whatever the notes say, then prints a line such as
  `Done with 1 open Finding and 1 failing Check.` (on standard error with `--json`).

### Ready work

```sh
forge-records ready
forge-records ready --project forge
forge-records ready --no-projects --planning --include-hitl --blocked
```

`ready` lists the Open Tasks that `record start` would accept, newest first: every Record they wait
for is Done and their parent Spec, if any, is not Open. `--planning` adds Specs, Wayfinders and
Initiatives, `--include-hitl` adds Grillings, and `--blocked` adds what may not start yet.
`--project` and `--no-projects` filter by Project Scope as in `record list`. With `--json` each
entry holds the Record, its unfinished prerequisites in `blocked_by` and its Open parent Spec, or
`null`, in `open_parent_spec`. Nothing is ever started for you.

## Checkout

A Task's Checkout records where its work happens: a Machine, and the canonical path of a folder on
it. Records stores it and shows it, and never creates, checks or removes the folder.

```sh
cd /home/me/work/factory/forge
forge-records checkout set 44
forge-records checkout set 44 /home/me/work/factory/forge-t44 --replace
forge-records checkout set 44 /home/me/work/factory/forge --machine build-box --replace
forge-records checkout clear 44
```

- `checkout set <task> [<path>]` takes the current directory when no path is given. The path must
  be an existing directory (else `invalid-folder`) below a Workspace Marker naming the Task's
  Workspace: below none it is `checkout-unlinked`, below another Workspace's
  `checkout-other-workspace`. The Task's id decides the Workspace, so neither command takes
  `--workspace`.
- The Machine is this host's short name in lowercase unless `--machine` names another.
- Setting the Checkout the Task already has changes nothing (`"changed":false`). Another one is
  refused with `checkout-exists`, unless `--replace` is given.
- Only an Open or In Progress Task takes a Checkout (`checkout-not-task`, `record-done`). A Done
  Task keeps its Checkout until it is reopened. Every change is in the Update Log.

With `--json`, `set` and `clear` answer

```json
{"task":44,"workspace":"factory","checkout":{"machine":"al","path":"/home/me/work/factory/forge"},"changed":true}
```

where `checkout` is `null` once cleared. The Record's own `checkout` field shows the same pair.

## Output and failures

Every command takes `--json`, before or after the command's own arguments.

- A success prints one JSON object on standard output, shaped as in the sections above. Without
  `--json` it prints lines for people, which may change.
- A failure prints `forge-records: <word>: <message>` on standard error, sometimes followed by a
  `hint:` line naming a command to run. With `--json` it also prints
  `{"error":{"word":"<word>","message":"…"}}` on standard output.

Exit codes: 0 for success, 1 for a refusal, 2 for `usage`, 6 when the daemon can't be used, 7 for
`unknown`, and 8 only from `daemon run`, when a restart can't help.

The failure words are stable, and skills may test for them:

| Word | Exit | Meaning |
| --- | --- | --- |
| `usage` | 2 | the arguments are not a command, or `FORGE_RECORDS_LOG` is no level |
| `refused` | 1 | another rule refused it, such as a daemon running during `contract restore`, a second daemon on one directory, or a directory others may enter |
| `invalid-id` | 1 | a Workspace Id or Slug breaks the id rule |
| `unknown-workspace` | 1 | no Workspace has this id |
| `workspace-in-use` | 1 | `workspace remove` of a Workspace that holds Records |
| `workspace-selection-required` | 1 | no `--workspace`, Project Reference or Workspace Marker selects a Workspace |
| `workspace-conflict` | 1 | `--workspace` and a Project Reference name different Workspaces |
| `cross-workspace-record` | 1 | the Projects or Records named belong to different Workspaces |
| `marker-exists` | 1 | `workspace link` where a marker names another Workspace |
| `marker-above` | 1 | `workspace link` below a folder that has a marker |
| `marker-invalid` | 1 | a `.forge-records` that is not exactly `workspace = "<id>"` |
| `no-marker` | 1 | `workspace unlink` where there is no marker |
| `invalid-folder` | 1 | the current directory, or a Checkout's folder, is missing, no directory, or can't be carried as text |
| `project-exists` | 1 | the Slug is registered with another Remote URL |
| `project-not-found` | 1 | the Workspace has no Project with this Slug |
| `project-in-use` | 1 | `project remove` of a Project in some Record's Project Scope |
| `invalid-project-reference` | 1 | a Project is neither a Slug nor `<workspace>/<slug>` |
| `record-not-found` | 1 | the selected Workspace has no Record with this id |
| `invalid-body` | 1 | the Body is blank |
| `unreadable-body` | 1 | `--body -` could not read standard input |
| `invalid-record-type` | 1 | the Record Type is none there is, or not one this command opens |
| `invalid-status` | 1 | the status is none there is |
| `invalid-project-scope` | 1 | the Project Scope has the wrong number of Projects for its Record Type |
| `empty-project-scope` | 1 | a Grilling of a scoped Wayfinder with no Project |
| `duplicate-project` | 1 | a Project named twice in one Project Scope |
| `missing-project` | 1 | a Task under a Wayfinder of several Projects names none |
| `scope-mismatch` | 1 | the Project Scope is not part of the parent's |
| `invalid-parent-type` | 1 | the parent or other end has a Record Type that can't take this link |
| `spec-done` | 1 | a new Task under a Done Spec |
| `invalid-relationship` | 1 | a link to itself, or one this pair of Records can't have |
| `unsupported-relationship-kind` | 1 | a kind other than `child-of`, `waits-for`, `generated-by` and `initiative` |
| `duplicate-relationship` | 1 | the link exists already |
| `relationship-not-found` | 1 | `unrelate` of a link that does not exist |
| `relationship-cycle` | 1 | the link would close a cycle |
| `child-already-related` | 1 | the child has a parent already |
| `initiative-already-attached` | 1 | the Record belongs to another Initiative already |
| `blocked-record-not-open` | 1 | a `waits-for` change while the waiting Record is not Open |
| `generated-record-not-open` | 1 | a `generated-by` change while the generated Record is not Open |
| `invalid-status-transition` | 1 | the Record is not in a status the move starts from |
| `dependencies-not-done` | 1 | `start` while a Record it waits for is not Done |
| `parent-spec-open` | 1 | `start` of a Task whose Spec is Open |
| `children-not-done` | 1 | `done` while a child is not Done |
| `resolution-required` | 1 | `done` from Open without `--message` |
| `invalid-resolution` | 1 | the Completion Resolution is blank |
| `invalid-message` | 1 | `reopen` without a nonblank `--message` |
| `parent-done` | 1 | `reopen` of a Done Record whose parent is Done |
| `invalid-comment` | 1 | the Comment is blank |
| `invalid-comment-author` | 1 | the author is blank |
| `comment-not-found` | 1 | no Comment has this id |
| `invalid-check` | 1 | a Check's name, text or author is blank |
| `check-not-found` | 1 | no Check has this id |
| `invalid-finding` | 1 | a Finding's text or author is blank |
| `finding-not-found` | 1 | no Finding has this id |
| `finding-open` | 1 | `finding reopen` of an Open Finding |
| `finding-resolved` | 1 | `finding resolve` of a Resolved Finding |
| `checkout-not-task` | 1 | a Checkout for a Record that is no Task |
| `record-done` | 1 | a Checkout change on a Done Task |
| `checkout-exists` | 1 | `checkout set` of another Checkout without `--replace` |
| `checkout-unlinked` | 1 | the Checkout's folder is below no Workspace Marker |
| `checkout-other-workspace` | 1 | the Checkout's folder is below a marker of another Workspace |
| `invalid-machine` | 1 | the Machine is blank |
| `invalid-path` | 1 | the Checkout's path is not absolute |
| `storage` | 1 | the daemon could not use its database, such as on a full disk |
| `no-openable-backup` | 1 | `contract restore` found a database it can't open and no backup it can |
| `reopen-unavailable` | 1 | a part of the daemon is missing from this build; should never be seen |
| `workspace-records-unavailable` | 1 | a part of the daemon is missing from this build; should never be seen |
| `workspace-unavailable` | 1 | a part of the daemon is missing from this build; should never be seen |
| `daemon-unavailable` | 6 | no daemon could be reached, or it closed the connection before answering |
| `version-mismatch` | 6 | the CLI and the daemon speak different protocols |
| `unsupported` | 6 | not on this platform |
| `unknown` | 7 | anything else |
| `migration-failed` | 8 | `daemon run`: the database could not be moved to its schema |
| `store-damaged` | 8 | `daemon run`: the database is damaged; see [Restore a backup](#restore-a-backup) |
| `store-not-a-database` | 8 | `daemon run`: `records.sqlite3` is no SQLite database |
| `store-not-records` | 8 | `daemon run`: the database is another program's |
| `store-unknown-schema` | 8 | `daemon run`: the database has a schema this build does not know, such as a newer one |
| `store-write-ahead-log` | 8 | `daemon run`: the database has a write-ahead log, which forge-records never makes |
| `store-missing` | 8 | `daemon run`: no database, but backups or a journal of one |

`contract restore` reports a database it can't use with the same `store-…` words, with exit 1.

When no daemon answers, every command retries for 5 s, then fails with `daemon-unavailable` and
exit 6. The message says `no socket` when there is no `records.sock`, and `stale socket` when the
daemon that made it no longer runs, and asks the Operator to run `forgeup start records`. The CLI
never starts the daemon or opens the database itself.

Only reaching the daemon is retried. Once the daemon has a request, the CLI waits for its answer as
long as it takes, and never sends it again. If the daemon closes the connection before answering,
the command fails with `daemon-unavailable` saying the operation may have completed: check with
`record show` or `record updates` before running it again.

## Upgrade

In a clean checkout of `main`:

```sh
git pull --ff-only
cargo build --release --locked -p forge-records
forgeup install target/release/forge-records
forgeup pin records 0.1.0+3333333
forgeup restart records
```

- The pin replaced becomes the one that `forgeup rollback records` returns to.
- `forge-records daemon status` then shows whether the daemon has the commit of this binary.
- Between the pin and the restart, commands run the new build against the old daemon, and fail with
  `version-mismatch` if the protocol numbers differ.
- A newer daemon moves an older database to its schema at start, forward only, after a checked copy
  in `backups/`. forge-records never deletes a backup.

## Stop and remove

```sh
forgeup stop records
forgeup start records
```

While it is stopped, commands fail after 5 s with `daemon-unavailable` and exit code 6. Records
stay. A stopped daemon does not start again at login.

To remove it, stop and unpin it, then remove each build that `forgeup list` shows:

```sh
forgeup stop records
forgeup unpin records
forgeup list
forgeup remove records 0.1.0+3333333
```

Then remove what you want of the rest: a `FORGE_RECORDS_LOG` line in
`~/.config/environment.d/forge.conf`, the Workspace Markers, and the directory, which holds every
Record and its backups. A later `pin` picks that directory up again.

## Standalone

forge-records needs no forgeup. Run the daemon in the foreground under a supervisor of your own,
such as a systemd user service you write:

```sh
cargo install --locked --path crates/records/forge-records --root ~/.local
forge-records daemon run --dir ~/.local/share/forge-records
```

- `daemon run` needs no environment. Without `--dir`, it uses `FORGE_RECORDS_DIR` if that is set
  and not empty, else `~/.local/share/forge-records`. `XDG_DATA_HOME` is ignored. It makes the
  directory, at mode 0700, if it is missing, and refuses one that is another user's or that others
  may enter.
- Every other command finds the daemon's socket in that same directory, so set
  `FORGE_RECORDS_DIR` for them when the daemon has another `--dir`.
- `FORGE_RECORDS_LOG` sets the log level, as above. The log goes to standard error.
- SIGTERM or SIGINT stops it, with exit 0. A second daemon on the same directory is refused while
  the first holds `records.lock`.
- Exit 8 means another start cannot help: a migration failed (`migration-failed`), or the database
  was refused (a `store-…` word), as in [Restore a backup](#restore-a-backup). Do not restart it
  then. Any other failure may pass.
- `FORGE_RECORDS_DIR` is the only variable that selects where forge-records keeps its files;
  `FORGE_RECORDS_LOG` only sets the daemon's log level.

To try a build from source without touching the Profile's Records, give it a scratch directory of
its own. From the repository root:

```sh
cargo build --release --locked -p forge-records
target/release/forge-records daemon run --dir /tmp/records-scratch
```

Then, in another shell, point the CLI at it:

```sh
export FORGE_RECORDS_DIR=/tmp/records-scratch
target/release/forge-records daemon status
target/release/forge-records workspace add scratch
```

Stop the daemon with Ctrl-C. `cargo run -p forge-records -- daemon run --dir /tmp/records-scratch`
does the same without a separate build.

Upgrades and rollbacks are then yours: stop the daemon, put the other binary in place, run
`forge-records contract restore --dir ~/.local/share/forge-records` with it when going back, and
start it again.

## Back up

Only a migration makes a backup by itself, named `schema-`, the schema the database had and the
time. To make one by hand, stop the daemon, look for a `records.sqlite3-journal`, and copy the
database:

```sh
forgeup stop records
cd ~/.local/share/forge/profiles/default/records
ls
cp records.sqlite3 backups/by-hand-2026-12-01.sqlite3
forgeup start records
```

If that journal exists, a transaction was interrupted and the database alone is not whole. Start the
daemon, which undoes that transaction, and begin again. A lost disk loses the backups on it, so copy
them elsewhere too. Workspace Markers live in your folders, backed up with them.

## Restore a backup

The daemon refuses to start, and leaves everything untouched, when `records.sqlite3` is damaged, not
a records database, has a write-ahead log, is of an unknown or newer schema, or is missing while
backups or a journal of it exist. It then exits with code 8, as after a failed migration, and
forgeup does not start it again. Find out which it was:

```sh
forgeup logs records --lines 20
```

Restoring is not always the answer:

- A database of a newer schema needs the newer binary: see [Upgrade](#upgrade). To go back
  instead, see [Roll back](#roll-back).
- A failed migration left the database unchanged. The previous build still runs on it, so roll back
  without restoring.

Restoring loses every Record and change made since the backup. Put the present database in
`set-aside/`, with its journal if it has one, and copy your backup into its place:

```sh
forgeup stop records
cd ~/.local/share/forge/profiles/default/records
ls . backups set-aside
mkdir -p -m 700 set-aside
mv records.sqlite3 set-aside/by-hand-2026-12-01.sqlite3
mv records.sqlite3-journal set-aside/by-hand-2026-12-01.sqlite3-journal
cp backups/by-hand-2026-12-01.sqlite3 records.sqlite3
forgeup start records
forge-records daemon status
```

- Try both `mv` commands, even if the database is missing: a journal that stayed could be applied to
  the restored database. Each fails harmlessly if its file does not exist.
- The daemon never reads `set-aside/`, and nothing in it counts as a backup or a journal. Use a name
  there that is not taken.
- A backup of an older schema is migrated at start, after another backup.

To start with an empty database instead, put `records.sqlite3` and its journal in `set-aside/`, and
everything in `backups/` too, since no new database is made while backups exist.

## Roll back

To go back to the build pinned before the last `pin`:

```sh
forgeup rollback records
```

It stops the daemon and has the previous build run its `contract restore`. That does nothing if the
database has a schema the previous build can open. If the database is newer, it moves the database
to `set-aside/`, named `schema-`, its schema and the time, and copies the newest backup in
`backups/` that the previous build can open into its place. The backup stays. Without such a backup
it changes nothing and the rollback fails (`no-openable-backup`). Then the previous build is pinned
and started again.

Rolling back **across a migration** therefore loses every Record and change since it. The
set-aside database keeps them, but only a build of its schema can open it.

To go back further, install and pin the older build, here of commit `1111111`, and restore with it
before it starts:

```sh
git switch --detach 1111111
cargo build --release --locked -p forge-records
forgeup install target/release/forge-records
forgeup pin records 0.1.0+1111111
forgeup stop records
forge-records contract restore --dir ~/.local/share/forge/profiles/default/records
forgeup start records
```

`contract restore` refuses while the daemon runs, and prints one line: what it found, or which
backup it used and where the database went. With `--json` it prints the same as an object, such as
`{"found":"openable","restored":false,"schema":1}`. `forge-records contract identity` prints a
build's name, version, commit and Tool Contract as JSON, which forgeup reads on `install`.

If a restore is interrupted after it set the database aside and before the backup was in place,
there is no `records.sqlite3` while backups exist, so the daemon refuses with exit 8. Finish by
hand: delete any `records.sqlite3.new`, then copy the backup the restore chose, the newest
`schema-` one the build can open, to `records.sqlite3`, or move the set-aside database back.

## Accepted limits

- **Registrations are matched with forge-workspaces by convention only.** A Workspace or Project
  registered in one Tool and not the other, or under another id, is noticed by neither.
- **Choosing a Workspace is routing, not authentication.** Every process of the user who owns the
  socket can read and change every Workspace's Records, and a stated author is only a claim.
- **A Checkout is what the caller said.** Nothing checks later that its folder still exists, or
  that its Machine is named right.
- **Records are never deleted.** A Workspace or Project that a Record names stays registered.
- **A rollback across a migration loses every change since it. Losing the disk loses them all.**
- Linux only. forgeup does not run elsewhere, and on other platforms the program reports
  `unsupported`.
