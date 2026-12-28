# forge-records

For the Operator: the person who runs forge-records on a machine, and for whoever writes the agents'
instructions for it. Terms are in its [glossary](CONTEXT.md); why it is one local daemon behind an
owner-only socket is in [ADR-0015](docs/adr/0015-one-local-daemon-over-an-owner-only-unix-socket.md),
why a Profile has one board is in [ADR-0017](docs/adr/0017-one-board-per-profile.md), why Projects
have no folders is in [ADR-0016](docs/adr/0016-workspaces-are-ids-and-projects-have-no-folders.md),
and why a Project Scope can change is in
[ADR-0019](docs/adr/0019-project-scope-can-change-until-done.md).

forge-records tracks work from planning to completion, on one board per Profile. The board holds
Records: Specs, Tasks, Wayfinders, Grillings, Initiatives and generic Records, with their
Relationships, Comments, Checks, Findings and Update Log, and the Projects they are scoped to. For
separate boards, use separate Profiles. It is a Tool of the Forge family, named `records`, and its
program is `forge-records`. It depends on no other Tool and on no part of Forge but the
[Tool Contract](../../docs/tool-contract.md), under the rules of
[ADR-0007](../../docs/adr/0007-what-tools-may-share.md). A Project Id means the same in another Tool
only because you register it alike
([ADR-0008](../../docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md)).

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

## Projects

A Project is a Project Id, such as `forge`, with an optional Remote URL. It belongs to the whole
board and has no folder, and Records never finds one from the current directory: a command names it.

```sh
forge-records project add forge --remote-url git@github.com:albizures/forge.git
forge-records project add life-engine
forge-records project list
forge-records project edit forge --remote-url https://github.com/albizures/forge.git
forge-records project edit life-engine --clear-remote-url
forge-records project remove life-engine
```

- A Project Id has 1 to 64 ASCII letters, digits, `-` and `_`, and starts with a letter or digit.
  Ids are compared exactly and never change. Anything else, such as `factory/forge`, is refused with
  `invalid-id`.
- Adding an id that is registered already with the same Remote URL (compared exactly, as typed; none
  equals none) changes nothing and answers `added: false`, so a resend is safe. Adding it with
  another Remote URL is refused with `project-exists`; use `project edit` to change one. Removing an
  unknown Project is still refused with `project-not-found`: a remove cannot tell a resend from a
  typo.
- The Remote URL is a label for the repository, stored as typed. Records never checks it against
  git, and two Projects may share one.
- `project remove` is refused with `project-in-use` while any Record has the Project in its Project
  Scope. [`record project remove`](#change-the-project-scope) takes it out of one.

With `--json`, `project add` answers with the Project and `added` (`false` on a repeat),
`project edit` with the Project alone, `project list` with `{"projects":[…]}`, and `project remove`
with `{"project":"life-engine","removed":true}`:

```json
{"id":"forge","remote_url":"git@github.com:albizures/forge.git","added":true}
```

## Records

A Record has a numeric id, a nonblank Markdown Body, a Record Type that never changes, and a Project
Scope that [can change until it is Done](#change-the-project-scope). It is Open, In Progress or Done.
Its id is enough to find it, from any folder.

### Open work

```sh
forge-records record open --type spec --body 'Deliver the capability' --project forge
forge-records record open --type task --body 'Implement the capability' --under 42
forge-records record open --type task --body 'Standalone fix' --project forge
forge-records record open --type task --body 'Projectless research' --no-projects
forge-records record open --type wayfinder --body 'Discover the route' --project forge --project life-engine
forge-records record open --type task --body 'Explore options' --under 43 --project forge
forge-records record open --type grilling --body 'Choose the route' --under 43
forge-records record open --type initiative --body 'Coordinate delivery' --project forge --project life-engine
forge-records record open --type generic --body 'Cross-project investigation' --project forge --project life-engine
forge-records record open --type generic --body 'Research outside every Project' --no-projects
forge-records record open --type task --body - --project forge
forge-records record relate 46 --kind generated-by --to 41
```

- `--type` is a type of the Current Scheme Version, the newest one registered on the board. Every
  board has `default@1`'s: `generic`, `spec`, `task`, `wayfinder`, `grilling` and `initiative`.
  Another name is refused with `unknown-record-type`, which lists the version's types.
- The new Record is pinned to that Scheme Version, which the answer names:
  `Opened task 44 (open, default@1)`.
- Without `--under`, a Record needs either `--project` or `--no-projects`, never both, and fails
  with `usage` without: a Projectless Record never gains a Project, so a forgotten flag would leave
  it Projectless for good. Where forge-workspaces is in use, `forge-workspaces here` shows which
  Project the current folder belongs to. A Grilling opens only under a parent (`parent-required`).
- Each type has a Project Count: a Spec has exactly one Project, a Task at most one, and the others
  any number (`project-count`).
- `--under` opens a child of that Record, linked through the `tree` Kind that allows the pair: on
  `default@1`, `child-of`, from a Task to a Spec or Wayfinder, a Grilling to a Wayfinder, and a
  generic Record to a generic Record or a Task. Any other pair is refused with `pair-not-allowed`.
  `--kind` names the Kind only when two allow the pair (`ambiguous-kind`).
- A child takes its parent's whole Project Scope, or the part of it named with `--project`; a
  scope outside the parent's, or an empty one under a parent with Projects, is refused with
  `scope-mismatch`. Its type's Project Count then applies, so a Task under a Wayfinder of several
  Projects names one.
- A Done Record never gains a child (`parent-done`).
- `--body -` reads the Body from standard input. To record where a Record came from, relate it
  with `generated-by` while it is Open.
- Research, prototypes and reviews are Tasks too; say which in the Body.

With `--json`, opening, `record show` and the lifecycle commands answer with the Record:

```json
{"id":44,"record_type":"task","scheme":{"name":"default","version":1},"capabilities":["checks","findings","checkout"],"body":"Standalone fix","project_scope":["forge"],"status":"open","completion_resolution":null,"relationships":[{"kind":"waits-for","behaviour":"prerequisite","from_id":44,"from_type":"task","from_title":"Standalone fix","to_id":41,"to_type":"task","to_title":"Add the parser"}],"checkout":null}
```

`scheme` is the Scheme Version the Record is pinned to; its human header reads
`task 44 (open, default@1)`. `capabilities` are what its type turns on in that version, of
`checks`, `findings` and `checkout`; people never see them.

A relationship is read from its dependent side, as declared: `from_id` is the child, the waiting
Record, the member or the generated Record. `behaviour` is `tree`, `prerequisite`, `group` or
`origin`. `from_type`, `from_title`, `to_type` and `to_title` are the type and title of each end. For
people it prints both types, and the title of the Record at the other end only. Showing Task 44,
then Task 41:

```text
Relationship waits-for task 44 -> task 41 (Add the parser)
Relationship waits-for task 44 (Standalone fix) -> task 41
```

A title is the first line of a Record's Body that still has text without its heading marks, the
`#`s. It is not cut, and not stored: it follows the Body. When no line has any text, the title is
`""` and the parentheses are left out.

`record show` adds the number of open Findings and the current verdict per Check name
(`open_findings` and `checks`), each only when the type has that Capability.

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

- `record edit` replaces the whole Body. `--body -` reads the new one from standard input.
- `record list` lists the whole board, newest first. `--project` keeps the Records whose Project
  Scope includes one Project, and `--no-projects` the Projectless ones. An unregistered Project is refused with `project-not-found`, so that a
  typo never reads as no work. `--status` takes `open`,
  `in-progress` or `done`; `--type` takes any type name and matches it on every Scheme
  Version; only a name no version on the board declares is refused (`unknown-record-type`).
- A Body can be edited until the Record is Done, and again after it is reopened.
- Comments never change. `record updates` is the Update Log, which Records writes itself: every
  change to a Record, newest first.
- An entry says what it is about. A relationship's entry names the other Record by its type and
  number, as in `relationship-added spec 42 (child-of)`, and a Comment's names the Comment, as in
  `comment-added Comment 338`. With `--json`, a relationship's entry has `related_record_id`,
  `related_record_type` and `relationship_kind`, and a Comment's has `comment_id`. Entries that
  name no other Record leave out `related_record_type`.

### Change the Project Scope

When work turns out to concern another Project, add it to the Record. Remove one that was added by
mistake:

```sh
forge-records record project add 43 billing
forge-records record open --type task --body 'Bill for it' --under 43 --project billing
forge-records record project add 43 ledger
forge-records record project remove 43 ledger
```

- `record project add <id> <project>` adds one registered Project to an Open or In Progress Record of
  any type. `record project remove <id> <project>` removes one, to undo a mistaken addition. The
  top-level `project add` and `project remove` are other commands: they register a Project on the
  board and remove it from there.
- Only that Record changes. Its children keep their scopes, and new ones take its present scope
  unless `--project` narrows it.
- Adding a Project the Record already holds changes nothing (`"changed":false`), so a resend is safe.
  A removal that succeeds always changed something: a repeat is refused, since it can't be told from
  a typo.
- The first of these rules that applies refuses an addition: a Done Record takes no change, even one that
  would do nothing (`record-done`); the Project must be registered (`project-not-found`); a
  Projectless Record stays Projectless (`record-projectless`); the type's Project Count limits how
  many it holds (`project-count`); and the Record's parent, and each Record it waits for through a
  `scope = "within"` pair, must hold the Project already, whatever their status (`scope-mismatch`,
  which names the Record that lacks it). That message then lists what to do first, in order:
  `first reopen Record 41, then add billing to Record 41`. When no such steps would work
  while the Records stay linked, as when one of them is at its Project Count, it says to open
  another Record for the work instead.
- The first of these rules that applies refuses a removal: a Done Record takes no change
  (`record-done`); the Project must be registered (`project-not-found`) and in the Record's scope
  (`project-not-in-scope`); the last Project stays (`last-project`); and no child, and no Record
  waiting for this one through a `scope = "within"` pair, may hold the Project, not even a Done one
  (`scope-mismatch`, which names the Record that holds it). It counts while the two are linked.
- To correct a Done Record, reopen it, change its scope and finish it again.
- Each addition is a `project-added` entry in the Update Log and each removal a `project-removed`
  one, with its `project_id`. A refused or repeated change writes none. Over RPC, `record_projectAdd`
  and `record_projectRemove` take `record` and `project`.

Both name the Record by its type and number, also when nothing changed:

```text
Added billing to wayfinder 43; its Projects are billing, forge, life-engine
wayfinder 43 already has billing; nothing changed. Its Projects are billing, forge, life-engine
Removed ledger from wayfinder 43; its Projects are billing, forge, life-engine
```

With `--json` both answer with the Record's id and type, its resulting Project Scope and whether it
changed:

```json
{"record":43,"record_type":"wayfinder","project_scope":["billing","forge","life-engine"],"changed":true}
```

### Relationships

```sh
forge-records record relate 45 --kind waits-for --to 44
forge-records record unrelate 45 --kind waits-for --to 44
forge-records record relate 46 --kind generated-by --to 41
forge-records record relate 47 --kind child-of --to 46
forge-records record relate 42 --kind part-of --to 40
forge-records record unrelate 42 --kind part-of --to 40
```

`--kind` takes any Kind the deciding Scheme Version declares: the version both Records are on, or
the later of the two. Any other name is refused with `unknown-kind`, which lists that version's
Kinds, and a pair of types the Kind does not allow with `pair-not-allowed`. A link reads from its
dependent side, and its Kind's Behaviour fixes its rules. On `default@1`:

- `waits-for` (prerequisite) points from the waiting Record to its prerequisite, and is the only
  prerequisite Kind. It joins Tasks to Tasks and Specs to Specs, across Projects too, and a Task
  to a Grilling that holds its Project. It can change only while the waiting Record is Open.
- `generated-by` (origin) records provenance, and orders nothing. It can change only while the
  generated Record is Open.
- `child-of` (tree) nests a generic Record under a generic Record or a Task whose Project Scope
  holds its own; these pairs are `relink`, so they can be related and unrelated at any time. A
  child has one parent, and a Done Record gains no child (`parent-done`). A Task's or Grilling's
  parent is chosen when it is opened, and never changes (`link-at-open-only`).
- `part-of` (group) attaches a Spec or Wayfinder to one Initiative, at any status. It nests and
  orders nothing.
- Cycles, self-links and duplicates are refused. Any two Records may be linked whatever their
  Projects, unless a rule above says otherwise.

### Lifecycle

```sh
forge-records record start 44
forge-records record done 44 --message 'Implemented and verified'
forge-records record reopen 44 --message 'Reverted; the fix broke the build'
```

Any caller moves any Record; no owner is stored. Only these refuse a move:

- `start`, from Open to In Progress: the Record is not Open (`invalid-status-transition`), a
  Record it waits for is not Done (`dependencies-not-done`), or its parent is of a Draft Type and
  still Open (`parent-draft-open`). On `default@1` the Spec is the Draft Type: an Open Spec is a
  draft plan; start it to let its Tasks start.
- `done`, from Open or In Progress: a child is not Done (`children-not-done`). From Open it needs a
  nonblank `--message`, the Completion Resolution (`resolution-required`).
- `reopen`, from In Progress or Done to Open: it needs a nonblank `--message`, and a Done Record
  whose parent is Done stays Done (`parent-done`). The Update Log keeps the message and the
  Completion Resolution it cleared.

A Done Record gains no new child (`parent-done`), though its unfinished children can still start.

### Checks and Findings

Checks and Findings are notes on any Record whose type turns them on, at any status. They never
refuse or change a move. A type without the Capability in its Record's Scheme Version refuses them
(`capability-not-enabled`), and `record show` leaves its section out. Every type of `default@1`
has both.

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

`ready` lists, from the whole board, the Open Records that `record start` would accept, newest
first: every Record they wait for is Done and their parent, if it is of a Draft Type, is not Open.
Each type's Ready Group in its Record's Scheme Version decides what is listed: `work` types always
(Tasks on `default@1`), `planning` types with `--planning` (Specs, Wayfinders and Initiatives),
`hitl` types with `--include-hitl` (Grillings), and `never` types never (Generic Records).
`--blocked` adds what may not start yet, and why: `blocked by task 41, bug 48` names the unfinished
Records it waits for, and `waiting for spec 42 to start` its Open Draft parent. `--project` and
`--no-projects` filter by Project Scope as in `record list`. Nothing is ever started for you.

With `--json` each entry holds the Record in `record`, and:

- `blocked_by`: the ids of the unfinished Records it waits for, such as `[41,48]`.
- `blockers`: the same Records in the same order, each with its type and title, as
  `{"id":41,"record_type":"task","title":"Add the parser"}`. Both lists are empty when it waits for
  none.
- `open_draft_parent`: its Open Draft parent, as `{"id":42,"record_type":"spec"}`, or `null`.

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

- `checkout set <record> [<path>]` takes the current directory when no path is given. The path must
  be an existing directory (else `invalid-folder`), and is stored with links resolved.
- The Machine is this host's short name in lowercase unless `--machine` names another.
- Setting the Checkout the Record already has changes nothing (`"changed":false`). Another one is
  refused with `checkout-exists`, unless `--replace` is given.
- Only an Open or In Progress Record whose type has the Checkout Capability takes a Checkout
  (`capability-not-enabled`, `record-done`); on `default@1` that is the Task. A Done Task keeps its
  Checkout until it is reopened. Every change is in the Update Log. Over RPC, `checkout.set` and
  `checkout.clear` name the Record as `record`.

`set` and `clear` name the Record by its type and number, also when nothing changed:

```text
task 44 Checkout al /home/me/work/factory/forge
task 44 already has Checkout al /home/me/work/factory/forge
Cleared task 44's Checkout
task 44 has no Checkout
```

With `--json`, they answer

```json
{"record":44,"record_type":"task","checkout":{"machine":"al","path":"/home/me/work/factory/forge"},"changed":true}
```

where `checkout` is `null` once cleared. The Record's own `checkout` field shows the same pair.

## Record Schemes

A board's Record Types and Relationship Kinds come from its Record Scheme, `default`, in numbered
Scheme Versions. Every board has `default@1`, built in, with the six types and four Kinds of
[Open work](#open-work). To change them, print a version as a Scheme file, edit it and register it:

```sh
forge-records scheme show default@1 > board.toml
forge-records scheme check board.toml
forge-records scheme register board.toml
forge-records scheme list
forge-records scheme show default@2 --source
```

- `scheme register <path>` reads the file and registers it as the next version, numbered by Forge:
  `Registered default@2`. New Records pin to it; Records already open keep their own version, and
  with it their types' rules and Capabilities. A registered version never changes, and editing
  the file afterwards does nothing until it is registered again.
- `scheme check <path>` runs every check `register` runs and registers nothing:
  `Would register default@2`.
- `scheme list` prints each version, oldest first, with when it was registered (UTC), `built-in`
  or `current`, and how many of its Records are not Done:
  `default@1  2026-12-21T09:00Z  built-in  3 open Records`.
- `scheme show [default@N]` prints a version, the current one by default, as a Scheme file with
  every default written out, after a comment line such as
  `# default@2, registered 2026-12-22T14:30Z, current`. `--source` prints the registered file word for word instead; `default@1` has none
  (`no-source`). A version the board lacks is refused with `unknown-scheme-version`.

A Scheme file:

```toml
scheme = "default"

[types.bug]
projects = "one"            # any | at-most-one | one          (default any)
ready = "hitl"              # work | hitl | planning | never   (default work)
draft = false               # its Open Records keep their children from starting
parent-required = false     # opens only with --under
capabilities = ["findings"] # of checks, findings, checkout (default none)

[kinds.child-of]
behaviour = "tree"          # tree | prerequisite | group | origin
pairs = [
  { from = "bug", to = "epic" },
  { from = "note", to = "bug", relink = true },   # relink: tree only
]

[kinds.waits-for]
behaviour = "prerequisite"
pairs = [{ from = "bug", to = "*", scope = "within" }]   # scope: prerequisite only
```

- Pairs read from the dependent side, and `*` is any type. Type and Kind names are lowercase
  kebab-case, and no Kind may share a name with a type.
- A version has at most one `prerequisite` Kind, and a `parent-required` type is the child of some
  `tree` pair.
- A Kind keeps its Behaviour on a board forever, even after a version drops it.
- A file whose definition matches the current version is refused with `scheme-unchanged`; comments
  and order don't count. An older version's file registers again as a new number.

A refused file registers nothing, and every problem is reported at once, one per line with its
word, where it is, and why:

```text
forge-records: scheme-refused: nothing was registered, because of 2 problems
unknown-key types.bug.colour is not a key of a Scheme file
undeclared-type kinds.child-of.pairs[0].to "epic" is not a Record Type of this Scheme
```

The problem words are `unknown-key`, `invalid-value`, `missing-key`, `wrong-scheme-name`,
`undeclared-type`, `name-clash`, `kind-behaviour-changed`, `second-prerequisite-kind` and
`parent-required-without-tree`. A TOML syntax error is `invalid-value`, located `line:column`,
and reported alone. With `--json` the error carries them as
`"problems":[{"word":…,"location":…,"message":…}]`; over RPC, `scheme_register` and
`scheme_check` put `{"word":"scheme-refused","problems":[…]}` in the error's `data`.

With `--json`, `register` and `check` answer `{"name":"default","version":2}`, `list` answers
`{"versions":[…]}` with `name`, `version`, `registered_at`, `built_in`, `current` and
`open_records`, and `show` answers with the same fields, the canonical `definition` as JSON, the
`canonical` Scheme file, without the header comment printed for people, and the `source`, `null`
for a built-in version.

## Output and failures

Every command takes `--json`, before or after the command's own arguments.

- A success prints one JSON object on standard output, shaped as in the sections above. Without
  `--json` it prints lines for people, which may change.
- A failure prints `forge-records: <word>: <message>` on standard error, sometimes followed by a
  `hint:` line naming a command to run. With `--json` it also prints
  `{"error":{"word":"<word>","message":"…"}}` on standard output. A refused Scheme file adds a
  line per problem, and `problems` in the JSON error (see [Record Schemes](#record-schemes)).

Exit codes: 0 for success, 1 for a refusal, 2 for `usage`, 6 when the daemon can't be used, 7 for
`unknown`, and 8 only from `daemon run`, when a restart can't help.

The failure words are stable, and skills may test for them:

| Word | Exit | Meaning |
| --- | --- | --- |
| `usage` | 2 | the arguments are not a command, or `FORGE_RECORDS_LOG` is no level |
| `refused` | 1 | another rule refused it, such as a daemon running during `contract restore`, a second daemon on one directory, or a directory others may enter |
| `invalid-id` | 1 | a Project Id breaks the id rule, such as `factory/forge` |
| `invalid-folder` | 1 | the current directory, or a Checkout's folder, is missing, no directory, or can't be carried as text |
| `project-exists` | 1 | the Project Id is registered with another Remote URL |
| `project-not-found` | 1 | no Project has this id |
| `project-in-use` | 1 | `project remove` of a Project in some Record's Project Scope |
| `record-not-found` | 1 | no Record has this id |
| `invalid-body` | 1 | the Body is blank |
| `unreadable-body` | 1 | `--body -` could not read standard input |
| `unknown-record-type` | 1 | the Current Scheme Version has no such type to open, or, for `record list --type`, no Scheme Version on the board declares it |
| `invalid-status` | 1 | the status is none there is |
| `project-count` | 1 | the Project Scope has the wrong number of Projects for its type's Project Count, such as a Task under a Wayfinder of several Projects that names none |
| `duplicate-project` | 1 | a Project named twice in one Project Scope |
| `missing-project-scope` | 1 | `record.open` over RPC without a parent or a Project Scope |
| `scope-mismatch` | 1 | the Project Scope is not part of the parent's, or is empty under a parent with Projects; or, for a `scope = "within"` prerequisite pair, the waiting Record's is not part of the prerequisite's; or `record project add` of a Project that such a parent or prerequisite lacks, or `record project remove` of one that a child or such a waiting Record holds |
| `parent-required` | 1 | opening a Parent Required type without a parent |
| `unknown-kind` | 1 | the deciding Scheme Version declares no such Kind; the message lists its Kinds |
| `pair-not-allowed` | 1 | the Kind does not allow this pair of Record Types on the deciding Scheme Version, or, at open, no `tree` Kind does or `--kind` names no `tree` Kind |
| `ambiguous-kind` | 1 | `record open --under`: two `tree` Kinds allow the pair, and `--kind` chooses neither |
| `link-at-open-only` | 1 | `relate` or `unrelate` of a `tree` pair that is not `relink`, such as a Task `child-of` a Spec |
| `duplicate-relationship` | 1 | the link exists already |
| `relationship-not-found` | 1 | `unrelate` of a link that does not exist |
| `relationship-cycle` | 1 | the link would close a cycle, or link a Record to itself |
| `child-already-related` | 1 | the child has a parent already |
| `group-already-set` | 1 | the Record is in a group of this Kind already, such as another Initiative through `part-of` |
| `blocked-record-not-open` | 1 | a prerequisite (`waits-for`) change while the waiting Record is not Open |
| `generated-record-not-open` | 1 | an origin (`generated-by`) change while the generated Record is not Open |
| `invalid-status-transition` | 1 | the Record is not in a status the move starts from |
| `dependencies-not-done` | 1 | `start` while a Record it waits for is not Done |
| `parent-draft-open` | 1 | `start` of a Record whose parent is of a Draft Type, such as a Spec, and still Open |
| `children-not-done` | 1 | `done` while a child is not Done |
| `resolution-required` | 1 | `done` from Open without `--message` |
| `invalid-resolution` | 1 | the Completion Resolution is blank |
| `invalid-message` | 1 | `reopen` without a nonblank `--message` |
| `parent-done` | 1 | a new child under a Done Record, by `record open --under` or `relate`, or `reopen` of a Done Record whose parent is Done |
| `invalid-comment` | 1 | the Comment is blank |
| `invalid-comment-author` | 1 | the author is blank |
| `comment-not-found` | 1 | no Comment has this id |
| `invalid-check` | 1 | a Check's name, text or author is blank |
| `check-not-found` | 1 | no Check has this id |
| `invalid-finding` | 1 | a Finding's text or author is blank |
| `finding-not-found` | 1 | no Finding has this id |
| `finding-open` | 1 | `finding reopen` of an Open Finding |
| `finding-resolved` | 1 | `finding resolve` of a Resolved Finding |
| `capability-not-enabled` | 1 | a Check, a Finding or a Checkout on a Record whose type has no such Capability in its Scheme Version |
| `record-done` | 1 | a Checkout or Project Scope change on a Done Record |
| `record-projectless` | 1 | `record project add` to a Projectless Record |
| `project-not-in-scope` | 1 | `record project remove` of a Project the Record doesn't hold |
| `last-project` | 1 | `record project remove` of the Record's only Project |
| `checkout-exists` | 1 | `checkout set` of another Checkout without `--replace` |
| `invalid-machine` | 1 | the Machine is blank |
| `invalid-path` | 1 | the Checkout's path is not absolute |
| `scheme-refused` | 1 | `scheme register` or `scheme check` of a file with problems, each listed after it |
| `scheme-unchanged` | 1 | `scheme register` or `scheme check` of a file that matches the Current Scheme Version |
| `unreadable-scheme-file` | 1 | `scheme register` or `scheme check` could not read the file |
| `unknown-scheme-version` | 1 | `scheme show` of a version the board lacks |
| `no-source` | 1 | `scheme show --source` of the built-in `default@1`, which no file made |
| `storage` | 1 | the daemon could not use its database, such as on a full disk |
| `no-openable-backup` | 1 | `contract restore` found a database it can't open and no backup it can |
| `reopen-unavailable` | 1 | a part of the daemon is missing from this build; should never be seen |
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
- If the new build is not what you want, `forgeup rollback records` brings back the old one, and the
  backup if the database was migrated: see [Roll back](#roll-back).

### From Workspaces to one board

The first migration, from schema 1 to 2, turns a database split into Workspaces into one board:

- Each Slug becomes the Project Id with the same text, and the Workspaces go. Record ids and
  everything the Records hold stay as they were, and new ones continue the numbering.
- `.forge-records` files, which linked folders to Workspaces, are ignored from then on. Keep them
  while you may still roll back: the older build reads them.

Protocol 2 comes with it, and breaks scripts and instructions written for the older build:

| Before | Now |
| --- | --- |
| the `workspace` commands, `here` and `--workspace` | gone, refused with `usage`: a Record's id is enough from any folder |
| a Project written `factory/forge` | `forge`; the old form is refused with `invalid-id` |
| `task open`, `wayfinder open` and `initiative open` without a scope made a Projectless Record | each needs `--project` or `--no-projects`, else `usage` |
| `record list` and `ready` covered one Workspace | both cover the whole board, unless `--project` or `--no-projects` filters them |
| a Record's `"workspace_id":"factory"` and `"project_scope":{"project_slugs":["factory/forge"]}` | no `workspace_id`, and `"project_scope":["forge"]` |
| a Project's `reference`, `workspace` and `slug` | `id` |
| `reference` in the answer of `project remove` | `project` |
| `workspace` in the answers of `checkout set` and `checkout clear` | gone |
| the failure words about Workspaces, markers, Project References and a Checkout's folder | gone; the [list of words](#output-and-failures) is complete |

If one Slug exists in two or more Workspaces, the daemon stops with `migration-failed` and exit 8,
even if the Remote URLs match or no Record uses them: forge-records never decides that two Projects
are one. The database stays as it was, beside its backup. The message names every such Slug, with
its Workspaces and Remote URLs, without any user name or password in front of a URL's host;
`forgeup logs records --lines 20` shows it. Go back to the old build, which still runs on that
database:

```sh
forgeup rollback records
```

- **If no Record uses one of the clashing Projects**, remove that one with the old build, naming its
  Workspace as that build does. It refuses with `project-in-use` if a Record does. Once each Slug is
  in one Workspace only, upgrade again:

  ```sh
  forge-records project remove personal/api
  forgeup pin records 0.1.0+3333333
  forgeup restart records
  ```

- **If Records use both**, this build can't migrate that board. Stay on the old build, or archive the
  board: put its database and backups aside as [Restore a backup](#restore-a-backup) describes, and
  start with an empty one.

### To Record Schemes

The migration from schema 2 to 3 pins every Record to `default@1`, the Scheme Version every Board
has, which keeps what each Record and link means. It refuses nothing.

- Links keep their Behaviour. `parent-child` becomes `child-of` and `initiative` becomes `part-of`,
  in links and in the Update Log; an Update without a Kind stays without one. `record updates` shows
  it without the Kind, and with `--json` its `relationship_kind` is `null`.
- Going back means restoring the schema-2 backup with the old build: see [Roll back](#roll-back).

Protocol 3 comes with it:

| Before | Now |
| --- | --- |
| `record relate … --kind initiative` | `--kind part-of` |
| a relationship's `"kind":"parent-child"` and `"kind":"initiative"` | `child-of` and `part-of`, also in the Update Log |
| a relationship's `parent_id` and `child_id` | gone; `behaviour`, and `from_id` is the dependent side |
| a Record's header `task 44 (open)` | `task 44 (open, default@1)`, and `scheme` in its JSON |
| `spec open`, `task open`, `wayfinder open`, `initiative open` and `record open` | `record open --type spec` (and `task`, `wayfinder`, `initiative`, `generic`) |
| `task under-spec --spec 42`, `task under-wayfinder --wayfinder 43` and `grilling open --wayfinder 43` | `record open --type task --under 42`, and so on; a child takes its parent's scope, or part of it with `--project` |
| `--generated-by 41` on open | `record relate <new> --kind generated-by --to 41` after it |
| `spec-done`, `invalid-parent-type` and `empty-project-scope` on open | `parent-done`, `pair-not-allowed` and `scope-mismatch` |
| the RPC methods `record_openSpec`, `record_openTask`, `record_openWayfinder`, `record_openInitiative`, `record_openTaskUnderSpec`, `record_openTaskUnderWayfinder` and `record_openGrillingUnderWayfinder` | `record_open` with `record_type`, and `parent_id`, `kind` and `project_scope` as needed |
| `unsupported-relationship-kind`, and the pointer from `builds-on`, `depends-on` and `ordering-only-depends-on` to `waits-for` | `unknown-kind`, listing the deciding version's Kinds |
| `invalid-relationship` from `relate` and `unrelate` | `pair-not-allowed`; `link-at-open-only` for a Task's or Grilling's parent; `scope-mismatch` for a Task waiting for a Grilling outside its Project; `relationship-cycle` for a link to itself |
| `initiative-already-attached` | `group-already-set` |
| `invalid-record-type` | `unknown-record-type`, naming the deciding version and its types |
| `invalid-project-scope` and `missing-project` on open | `project-count` for the wrong number of Projects, `missing-project-scope` for a Record opened without a parent or a scope |
| `parent-spec-open` from `start` | `parent-draft-open`, for an Open parent of any Draft Type |
| `checkout-not-task` | `capability-not-enabled`, for any type without Checkout |
| `ready --json`'s `open_parent_spec`, an id | `open_draft_parent`, an object `{"id":42,"record_type":"spec"}` |
| `"task"` in the answer of `checkout set` and `checkout clear` | `"record"` |
| `record list --type` took only the six types | any type some Scheme Version on the board declares, else `unknown-record-type` |
| a Generic attached to a Task could not be detached, and a Generic child needed its parent's exact Project Scope | it can be detached, and its scope may be any part of its parent's that is not empty when the parent's is not; a Done Record gains no child (`parent-done`) |

### To Project Scope changes in the Update Log

The migration from schema 3 to 4 lets the Update Log hold a Project added to a Record's scope
(`project-added`) and one removed from it (`project-removed`), each with its `project_id`. Records
opened before it can change their scope too: see [Change the Project Scope](#change-the-project-scope).
It refuses nothing, and changes no Record, link or entry.

Going back means restoring the schema-3 backup with the old build: see [Roll back](#roll-back).

### To the type of every referenced Record

Protocol 4 adds the Record's type to relationships, to entries of `record updates` about another
Record, to the blockers in `ready`, and to the answers of `checkout set`, `checkout clear`,
`record project add` and `record project remove`. Relationships, and the `blockers` of
`ready --json`, have titles too. Refusals still say `Record 44`. The database schema stays at 4, so
going back to a build of that schema restores no backup and loses nothing: see
[Roll back](#roll-back).

**After installing and pinning this build, run `forgeup restart records`.** Until then every command
that asks the daemon, `daemon status` included, is refused with `version-mismatch` (exit 6) before
anything is carried out.

The text for people changes:

| Before | Now |
| --- | --- |
| `Relationship child-of 45 -> 42`, showing Task 45 | `Relationship child-of task 45 -> spec 42 (Typed record ids)` |
| `Relationship child-of 45 -> 42`, showing Spec 42 | `Relationship child-of task 45 (Print the types) -> spec 42` |
| `relationship-added Record 42 (child-of)` in `record updates` | `relationship-added spec 42 (child-of)` |
| `comment-added Record 338` in `record updates`, though 338 is a Comment's id | `comment-added Comment 338`, and the same for `comment-deleted` |
| `blocked by [41, 48]` in `ready --blocked` | `blocked by task 41, bug 48` |
| `Record 44 Checkout al /home/me/work/factory/forge`, and the other answers of `checkout set` and `checkout clear` | `task 44 Checkout al /home/me/work/factory/forge` |
| `Added web to Record 44; its Projects are api, web`, and the other answers of `record project add` and `record project remove` | `Added web to task 44; its Projects are api, web` |

With `--json` there are new fields. Every field that was there keeps its name, type and value,
`blocked_by` included, so a script that reads fields by name needs no change:

| Answer | New fields |
| --- | --- |
| a relationship, wherever a Record is shown | `from_type`, `from_title`, `to_type` and `to_title` |
| an entry of `record updates` with a `related_record_id` | `related_record_type` |
| an entry of `ready` | `blockers`, with the `id`, `record_type` and `title` of each Record in `blocked_by` |
| `checkout set` and `checkout clear` | `record_type` |
| `record project add` and `record project remove` | `record_type` |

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
`~/.config/environment.d/forge.conf`, and the directory, which holds every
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
target/release/forge-records project add scratch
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
them elsewhere too.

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
  without restoring. If the message names Slugs in several Workspaces, see
  [From Workspaces to one board](#from-workspaces-to-one-board).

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
`{"found":"openable","restored":false,"schema":2}`. `forge-records contract identity` prints a
build's name, version, commit and Tool Contract as JSON, which forgeup reads on `install`.

If a restore is interrupted after it set the database aside and before the backup was in place,
there is no `records.sqlite3` while backups exist, so the daemon refuses with exit 8. Finish by
hand: delete any `records.sqlite3.new`, then copy the backup the restore chose, the newest
`schema-` one the build can open, to `records.sqlite3`, or move the set-aside database back.

## Accepted limits

- **Project Ids are matched with other Tools by convention only.** A Project registered in one Tool
  and not another, or under another id, is noticed by neither.
- **Unrelated work in one Profile shares a board.** Projectless Records have no Project to filter by,
  so they are only listed together.
- **There is no access control within the board.** Every process of the user who owns the socket can
  read and change every Record, and a stated author is only a claim.
- **A Checkout is what the caller said.** Nothing checks that its folder has to do with the Task,
  later that it still exists, or that its Machine is named right.
- **Records are never deleted.** A Project in a Record's Project Scope stays registered; one
  that only an Update Log names can be removed from the board.
- **A rollback across a migration loses every change since it. Losing the disk loses them all.**
- Linux only. forgeup does not run elsewhere, and on other platforms the program reports
  `unsupported`.
