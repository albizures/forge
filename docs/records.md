# Workspace-owned Records

Record commands use the selected Forgeup Revision, or an explicit
[endpoint override](development.md#run-a-manual-daemon). Add `--json` for structured
output. See [Project registration and selection](projects.md) for canonical roots,
nested Projects, Workspace-local slugs and qualified Project references.

## Select a Workspace

Every Record belongs to exactly one Forge Workspace. Select it with `--workspace`,
a qualified Project selector, or canonical client cwd containment, in that order.
Explicit selectors must agree; an explicit selector overrides cwd. There is no
saved default. Bare Record IDs do not select a Workspace.

```sh
forge record list --workspace personal --json
forge spec open --body 'Deliver the capability' --project personal/api
forge record show 42 --workspace personal --json
```

Outside all registered roots, supply a Workspace or qualified Project selector.
A list without a Project filter includes only the selected Workspace, not just
the containing Project. Empty Project scope means work within the Workspace but
outside any particular Project, never daemon-wide work. Identical Project slugs
in different Workspaces do not mix records or relationships.

Workspace selection is trusted-operator routing, not authentication or process
isolation.

## Inspect notes

`forge record show ID` shows the open Finding count and the current verdict per
Check name (`open_findings` and `checks` in JSON). `record list` and `ready` do
not show notes. See [Checks and Findings](#checks-and-findings).

## Open work

A Record has a nonblank Markdown body, an opaque numeric ID, immutable Workspace,
Record Type and Project Scope. Creation accepts `--body -` for stdin.

```sh
forge record open --body 'Cross-project investigation' --project api --project web
forge record open --body 'Workspace research' --no-projects --workspace personal
forge spec open --body 'Deliver the capability' --project api
forge task open --body 'Projectless research' --workspace personal
forge task under-spec --body 'Implement the capability' --spec 42 --workspace personal
forge initiative open --body 'Coordinate delivery' --project api --project web
forge wayfinder open --body 'Discover the route' --workspace personal
forge task under-wayfinder --body 'Explore options' --wayfinder 43 --workspace personal
forge grilling open --body 'Choose the route' --wayfinder 43 --workspace personal
```

- Generic Records accept repeatable Projects or explicit `--no-projects`.
- Specs require exactly one Project; Spec Tasks inherit its scope and parentage.
- Standalone Tasks may have zero or one Project.
- Wayfinders and Initiatives may have zero or more Projects in one Workspace.
- A Task under a Project-scoped Wayfinder selects one of its Projects (inferred
  when there is only one). A Projectless Wayfinder's Task remains Projectless.
- Grillings inherit the Wayfinder's entire scope or select a nonempty subset;
  Projectless Wayfinder children inherit empty scope.
- Describe research, prototype, and review deliverables in the Task body; they are not separate execution categories.

## Relationships and lifecycle

```sh
forge record relate 44 --kind waits-for --to 45 --workspace personal
forge record relate 44 --kind generated-by --to 41 --workspace personal
forge record relate 42 --kind initiative --to 40 --workspace personal
forge record unrelate 42 --kind initiative --to 40 --workspace personal
forge record start 44 --workspace personal
forge record done 44 --message 'Implemented and verified' --workspace personal
```

Relationships cannot cross Workspaces: this includes parentage, dependencies,
provenance and Initiative membership. Mixed-Workspace Project scopes and failed
creation-time provenance leave no partial Records, relationships or update logs.

Typed parentage is chosen at creation and cannot be changed with generic
relationship commands. Generic Records may form nested `child-of` hierarchies;
a Generic child may attach to a Generic or Task parent with identical scope.
A child has at most one parent and cycles are forbidden.

`waits-for` points from blocked Record to prerequisite. Same-type Tasks or Specs
may wait for each other, including cross-Project and Projectless cases; a Task may
also wait for a Grilling containing its Project (or both may be Projectless).
Waits-For is the only prerequisite link. Cycles, self-links and duplicates are
refused. A link may be added or removed only while the waiting Record is Open; a
started or Done parent Spec does not freeze its Open Tasks' links. Each change
logs a Relationship Update on both Records.
`generated-by` is provenance, independent of lifecycle ordering; it may cross
Project scopes within one Workspace. Opening commands accept
repeatable `--generated-by`; corrections require the generated Record to be Open.

To make a Record wait for another, create a Waits-For Relationship:

```sh
forge record relate 44 --kind waits-for --to 45 --workspace personal
forge record show 44 --workspace personal --json
forge record unrelate 44 --kind waits-for --to 45 --workspace personal
```

`builds-on`, `depends-on` and `ordering-only-depends-on` are refused, on the CLI
and the RPC, with an error naming `waits-for`. Older Update Log entries keep the
`depends-on` wording they were written with; new entries say `waits-for`. Forge no
longer posts `forge-dependency` Comments; old ones stay. It does not change daemon
Management Protocol 1 or offline upgrade interface 2.

An Open Spec is a draft plan: its Tasks cannot start until the Spec starts.
Starting a Spec validates nothing about its plan. Tasks may be added under an
Open or In Progress Spec; a Done Spec refuses new Tasks with `spec-done`.

A Spec or Wayfinder may belong to one Initiative. Membership is non-hierarchical,
independent of lifecycle, and explicitly detachable; it neither reparents Records
nor creates dependencies.

### Lifecycle

Any client moves any Record; no owner is stored. Only these refuse a move:

- `start` (Open to In Progress): the Record is not Open
  (`invalid-status-transition`), a direct prerequisite is not Done
  (`dependencies-not-done`), or its parent Spec is Open (`parent-spec-open`).
  There is no override.
- `done` (Open or In Progress to Done, every Record Type): a child is not Done
  (`children-not-done`). From Open, a nonblank `--message` (the Completion
  Resolution) is required (`resolution-required`); from In Progress it is optional.
  Prerequisites, Checks and Findings are never read.
- `reopen` (In Progress or Done to Open): a nonblank `--message` is required, and a
  Done Record whose parent is Done stays Done (`parent-done`). An In Progress child
  of a Done Spec may be reopened. Dependents already started are left alone.

```sh
forge record done 44 --message 'Shipped in another repository' --workspace personal
forge record reopen 44 --message 'Reverted; the fix broke the build' --workspace personal
```

The `reopened` Update carries the explanation and the cleared Completion
Resolution as `message` and `previous_resolution`, so reopening loses nothing.
Body edits are allowed until Done, and again after reopen; they log only
`body-edited` and change nothing else. Opening a Task reads no Git. Records are
retained rather than deleted, Comments are immutable, and `record updates` is
the Forge-authored Update Log.

Forced completion is gone. A Record that an older version force-completed still
shows `forced_completion` (its Update ID, actor, resolution and bypassed gates)
in `record show`, as history.

## Checks and Findings

Checks and Findings are optional notes on any Record Type, at any status, Done
included. They never refuse or change `start`, `done`, `reopen` or any other
operation, and each write logs one Update and does nothing else. A new Record
has no Checks.

A **Check** is one immutable entry: a free-text name, a `pass` or `fail`
verdict, nonblank text, an optional author and a time. Checking again means
adding another Check with the same name. Names are compared trimmed and
ignoring case; within a Record the newest Check of a name is current and older
ones are history. Deleting a Check added by mistake leaves a content-free
`check-deleted` Update, and the previous Check of that name becomes current.
Check IDs are never reused, even after the newest Check is deleted.

```sh
forge record check add 44 --name Review --verdict fail \
  --message 'Breaks on empty input' --author reviewer --workspace personal --json
forge record check add 44 --name review --verdict pass \
  --message 'Fixed in 1a2b3c4' --workspace personal --json
forge record check list 44 --workspace personal --json
forge record check delete <check-id> --workspace personal --json
```

A **Finding** describes one problem: nonblank text, an optional author, and a
state of Open or Resolved. Resolving and reopening each need an explanation and
are kept as activities. Resolving a Resolved Finding (`finding-resolved`) or
reopening an Open one (`finding-open`) is refused. Findings are never edited or
deleted; discussion goes in Comments.

```sh
forge record finding raise 44 --message 'Breaks on empty input' \
  --author reviewer --workspace personal --json
forge record finding resolve 2 --message 'Fixed in 1a2b3c4' --workspace personal --json
forge record finding reopen 2 --message 'Still breaks on empty input' --workspace personal --json
forge record finding list 44 --open --workspace personal --json
```

Lists are newest first and unpaged, like Comments; `finding list` includes each
Finding's activities, newest first. A blank name, text or author is refused with
`invalid-check` or `invalid-finding`. Nothing verifies a commit named in a note.

`record done` succeeds whatever the notes say. When the Record has open Findings
or a current failing Check, it prints one line saying how many, such as
`Done with 1 open Finding and 1 failing Check.` (on stderr with `--json`).

### Notes from schema 20

The upgrade to schema 21 turned past Assessments into Checks and kept past
Findings. Each Assessment became one Check with the Assessment's ID, its old
Check's name, text, actor (as author) and time, and as labels its commit and an
Assignment ID that differed from the actor. A past invalidation marks the Check
it cancelled (`invalidated`); if the newest Check of a name is invalidated, the
name has no current verdict until a new Check is added. Checks never assessed
were dropped. Findings kept their IDs and activities, with the old severity,
blocking flag, state, action names, responses and amendment text as labels; Open
and AwaitingReview became Open, Resolved and Dismissed became Resolved. Migrated
Checks cannot be deleted (`migrated-note`), and a migrated Resolved Finding
cannot be reopened; raise a new one.

## Workflow readiness

```sh
forge ready --workspace personal --json
forge ready --workspace personal --planning --include-hitl --blocked --json
```

By default, readiness lists exactly the Open Tasks that `record start` would
accept: every direct prerequisite is Done and the parent Spec, if any, is not
Open. Chains are not followed.
`--planning` also includes Specs, Wayfinders and Initiatives; `--include-hitl`
includes Grillings; Generic Records are never listed. `--blocked` also lists
Records that may not start yet. JSON gives each Record's unfinished direct
prerequisite IDs in `blocked_by` and its Open parent Spec's ID, or null, in
`open_parent_spec`. Ordering is newest first, like
Record listing. Every result remains in the selected Workspace.

Workflow eligibility is distinct from provider dispatchability. Registration, records,
planning and inspection work without dispatch profiles or a provider binding.
Dispatch readiness additionally requires both
profiles, a verified provider binding and present availability; workflow readiness
does not promise an Agent can be provisioned. See [Workspaces](workspaces.md) for
the ownership contract and [Managed Worktrees](worktrees.md) for checkout placement.

## RPC and persistence

All Record RPC methods use the same flattened selection envelope. For example,
the `record_show` request payload is `{"workspace":"personal","id":42}`;
alternatively send an absolute client `cwd`. Creation can select through qualified
Project references. Relative cwd, missing selection and contradictory selectors
are rejected before mutation; the daemon never substitutes its own cwd. Record
responses expose immutable `workspace_id` and qualified Project references.

The application/store contracts enforce ownership and relationship confinement,
not just the CLI. Scoped application instances and repository handles are
request-local; they never persist a default. Internal unselected repositories
remain available for daemon-wide diagnostic scans, not operator Record
request routing. SQLite constraints protect immutable ownership and prevent
cross-Workspace scope/relationship insertion. Retained Records, including
Projectless Records and Initiatives, prevent Workspace removal.

Only fresh stores and restart of the current marked schema revision are supported.
Unversioned or incompatible stores fail with `fresh-store-required` before schema
initialization, without conversion, deletion, or reset. Ordinary restart preserves
ownership, scopes, logs, Checks and Findings. A reset is a separate
operator action requiring safe ownership retirement and resource reconciliation.

Checks and Findings are stored in `checks`, `findings` and `finding_activities`,
owned through `record_id`. Their RPC methods are `record_checkAdd`,
`record_checkDelete`, `record_checkList`, `record_findingRaise`,
`record_findingResolve`, `record_findingReopen` and `record_findingList`; the
old Check, Finding, attempt, outcome and Check Template methods are not found.
Record creation and discovery reject obsolete classification inputs rather than
ignoring them.
