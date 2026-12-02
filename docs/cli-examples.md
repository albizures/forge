# CLI examples

Read [the Forge skill](../skills/forge/SKILL.md) first for CLI selection, scope, and role boundaries. IDs, Project Slugs, paths, and branches below are illustrative: substitute inspected values. Commands are independent examples, not a batch workflow. Add `--json` where supported for structured output; consult the selected CLI's subcommand help for exact flags.

## Connection and Project registration

```sh
forge status --server-url http://127.0.0.1:45004/rpc --json
forge workspace add personal --root /repos
forge add project /repos/alpha alpha --workspace personal
forge here
forge here --workspace personal --project alpha --json
forge here --project personal/alpha --json
```

Registration accepts a Git main checkout as its canonical Project root, within a selected Forge Workspace. The Repository needs an `origin` remote; independent clones are distinct Repositories. Project roots may equal their Workspace root or nest inside other Project roots; duplicate canonical roots, linked Worktrees and the reserved Workspace-relative `.forge/worktrees` subtree are rejected. Project slugs are immutable and unique within their Workspace.

Project selectors use `--workspace personal --project alpha` or the qualified `--project personal/alpha`. Explicit selection wins over cwd; contradictory selectors fail. Otherwise `here` selects the deepest containing Project root. Outside registered Workspaces, supply a Workspace or qualified Project selector; there is no saved default. Examples using short Project slugs below assume cwd is within the intended Workspace (or add `--workspace`). Project output exposes `reference`, `workspace_id`, local `slug`, and `project_root`; persist the returned `reference` in scope/configuration requests. See [Project registration and selection](projects.md).

## Forge Workspace registrations

```sh
forge workspace add personal --root /repos --name 'Personal projects'
forge workspace list --json
forge workspace show --workspace personal --json
forge workspace here
forge workspace rename personal 'My projects'
forge workspace remove personal
```

A Forge Workspace owns a fixed canonical filesystem root; it is not a terminal or provider container. IDs and roots are immutable, display names are editable, and equal or overlapping roots (including symlink aliases) are rejected. `show` and `here` prefer `--workspace`, otherwise infer from canonical cwd; outside all registered roots, supply an explicit selector. There is no saved default. Listing and registration work without selection. Removal requires an empty registration and leaves files and provider containers untouched.

Projects and every Record belong to one Forge Workspace. Record commands select it by `--workspace`, a qualified Project selector, or canonical client cwd. Bare Record IDs do not select a Workspace; outside registered roots, pass `--workspace`. Mixed-Workspace Project scopes, parentage, Initiative membership, dependencies and provenance are rejected atomically. Lists without a Project filter include only the selected Workspace. Managed Worktrees use the fixed Workspace-rooted layout. See [the Workspace guide](workspaces.md) for ownership, readiness, removal and development-store boundaries. Selection is routing, not authentication or OS isolation.

## Open work

```sh
forge record open --body 'Work outside a Project' --no-projects
forge record open --body 'Cross-project work' --project alpha --project beta
forge spec open --body 'Deliver the capability' --project alpha
forge initiative open --body 'Coordinate delivery' --workspace personal --project alpha --project beta
forge wayfinder open --body 'Explore the route' --project alpha --project beta
forge wayfinder open --body 'Workspace-wide discovery' --workspace personal
forge task open --body 'Deliberately scope-free investigation'
forge task open --body 'Standalone implementation' --project alpha
forge task under-spec --body - --spec 42
forge task under-wayfinder --body 'Compare alternatives' --wayfinder 43 --project alpha --generated-by 41
forge grilling open --body 'Resolve the scope decision' --wayfinder 43 --project alpha --project beta
```

Use `--body -` to read creation content from stdin. Supply stdin yourself; running that example alone waits for input. Repeat `--generated-by` for multiple generators. A multi-Project Wayfinder Task needs an explicit selected Project; a single-Project Wayfinder can supply it. A Grilling can omit Project flags to inherit its Wayfinder's entire scope. Initiatives and Wayfinders may have empty Project scope within a selected Workspace; children of a Projectless Wayfinder also have empty scope. Empty Project scope never means daemon-wide ownership.

## Inspect, edit, relate, complete

```sh
forge record show 42 --json
forge record list --project alpha --status open --type task --json
forge record comments 42
forge record updates 42
forge record edit 42 --body 'Revised canonical body'
forge record relate 44 --kind waits-for --to 45
forge record unrelate 44 --kind waits-for --to 45
forge record relate 44 --kind generated-by --to 41
forge record relate 46 --kind child-of --to 42
forge record relate 42 --kind initiative --to 40
forge record unrelate 42 --kind initiative --to 40
forge record start 44
forge record comment 44 --message 'Verified the outcome and recorded evidence.' --author operator
forge record done 44 --message 'Implemented and verified'
forge record reopen 44 --message 'Reverted; the fix broke the build'
```

For `child-of`, the first ID is the child; use typed creation commands for typed parent membership. Relationship handlers enforce Record Type constraints; generic relationship syntax is not a way to reparent typed work. Dependencies must be satisfied before starting, and a Task under an Open Spec cannot start; an agent-owned In Progress Task cannot gain a new dependency. Generated-By Relationships may cross Project Scopes within one Workspace and imply neither ordering nor lifecycle control. A Spec or Wayfinder may attach to one Initiative in the same Workspace; membership is independent of parentage and can be detached explicitly.

List status values are `open`, `in-progress`, and `done`; Record Types are `generic`, `spec`, `task`, `wayfinder`, `grilling`, and `initiative`. A list without a Project filter remains confined to the selected Workspace, not the containing Project. `record updates` is the Forge-authored Update Log, not editable history. Body edits and comment messages are inline strings, unlike creation's stdin support; do not assume `--body -` works for edit or that file flags exist.

### Completing and reopening

`done` works from Open or In Progress on every Record Type and is refused only
while a child is unfinished; from Open it needs a nonblank `--message`. `reopen`
returns In Progress or Done work to Open with a required `--message`, and keeps
the cleared resolution in its Update. See the [lifecycle](records.md#lifecycle).

```sh
forge record done 45 --message 'Finished in another repository' --json
```

### Checks and Findings

Optional notes on any Record, at any status. They never refuse a lifecycle move;
`done` only prints one line when Findings are open or a current Check fails.
The newest Check of a name (trimmed, case ignored) is current. See
[Checks and Findings](records.md#checks-and-findings).

```sh
forge record check add 44 --name Review --verdict pass --message 'Read the diff; tests cover it' --author reviewer
forge record check list 44 --json
forge record check delete 7
forge record finding raise 44 --message 'Empty input panics' --author reviewer
forge record finding resolve 3 --message 'Fixed in 1a2b3c4'
forge record finding reopen 3 --message 'Still panics on whitespace'
forge record finding list 44 --open --json
```

## Workflow readiness and planning

```sh
forge ready --workspace personal --json
forge ready --workspace personal --planning --include-hitl --blocked --json
```

`ready` lists Open Tasks whose direct prerequisites are Done. `--planning` also includes Specs, Wayfinders and Initiatives; `--include-hitl` includes Grillings. `--blocked` retains candidates with unfinished prerequisites in `blocked_by`. Results remain Workspace-local. This is workflow readiness; Forge starts nothing by itself.

## Managed Worktrees and hooks

```sh
forge project setup-hook set --project alpha 'cargo fetch'
forge project setup-hook clear --project alpha
forge worktree create 44 --branch feat/forge-44 --base main --json
forge worktree info 44 --json
forge worktree list --all --json
forge worktree doctor --json
forge worktree doctor --repair --json
forge worktree recover 44 --confirm-no-active-agent --json
forge worktree remove 44 --json
```

Select a Forge Workspace with `--workspace` or canonical cwd; worktree IDs, lists and doctor operations stay within it. Placement is fixed at `<workspace-root>/.forge/worktrees/<project-slug>/<record-id>`, including nested Projects. Restore redirected/symlinked placement before retrying; force does not bypass containment or open-Assignment/resource guards. Inspect the Task's Base Commit and ownership before choosing branch/base.

Hooks execute shell commands in newly created Managed Worktrees. A failed hook retains evidence and is never retried automatically. `doctor` diagnoses; `--repair` mutates. `recover --confirm-no-active-agent` is an operator assertion requiring verification that no agent is active. Removal is safety-checked; inspect dirty, missing, invalid, or agent-owned state rather than forcing cleanup. Forge does not automatically remove a Managed Worktree when its Task completes.
