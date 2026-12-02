---
name: forge
description: "Operate Forge records, project scope, relationships, lifecycle and managed worktrees through the Forge CLI."
---

# Forge workflow

**Forge starts no Agent and nothing runs automatically.** Every step is an explicit command: creating, readying or switching a Record starts nothing, and Forge neither watches, nudges, times out nor completes work. Track and complete work manually.

## Select the CLI and endpoint

Use the installed `forge`. When the task identifies an operation, inspect that subcommand's `--help` directly. For discovery within a known area, use recursive subtree help; use full recursive help only for broad discovery:

```sh
forge record list --help
forge help workspace --all
forge help --all
```

Recursive help accepts nested command paths. If an older revision lacks recursive help, fall back to ordinary subcommand `--help`. If the CLI or a required operation is missing, stop and request installation or an appropriate update. Switching to a source-built CLI is a separate, explicit Forge-development action.

Ordinary commands use Forgeup's Active Forge Revision. Use `--server-url` or `FORGE_SERVER_URL` only when an explicit endpoint override is intended. Forgeup is a separate program, not a Forge subcommand.

## Establish scope before writing

```sh
forge here
```

Select the Forge Workspace explicitly with `--workspace` or infer it from canonical client cwd. Outside registered roots, use an explicit Workspace or qualified Project selector; bare Record IDs do not select a Workspace. Confirm the intended Project before creating project-scoped work. If it cannot be determined, ask the human to select or register it. Creation commands require explicit Project or parent arguments where applicable; `here` does not supply implicit creation scope. Use a scope-free generic Record or standalone Task only when work is deliberately outside a Project.

- Spec: exactly one Project; may parent Tasks.
- Initiative: Workspace-owned coordination Record with zero or more Projects; Specs and Wayfinders may attach to it without becoming children.
- Wayfinder: zero or more Projects in one Workspace; may parent Tasks and Grillings.
- Task: leaf work, standalone or under a Spec/Wayfinder. A Project-scoped Wayfinder Task selects exactly one of its Projects; a Projectless Wayfinder Task remains Projectless; a Spec Task inherits its Project.
- Grilling: human-in-the-loop leaf child of a Wayfinder; inherits its Project Scope unless a non-empty subset is selected. A Projectless parent supplies empty scope.
- Generic Record: explicit Project Scope, including deliberately empty scope.

Use the Record Body for Markdown work content, including research, prototype, and review deliverables. Creation supports `--body -` for stdin; titles are not separate flags. Scope and typed parent membership are fixed when opened.

## Operate records

1. Inspect the Record, its Comments, and Update Log before changing it.
2. Declare prerequisites with `record relate --kind waits-for`; `--to` names the prerequisite. Waits-For is the only prerequisite link, and it changes only while the waiting Record is Open: to add a blocker found mid-work, `record reopen` first. `generated-by` records provenance, not a prerequisite or parent.
3. Advance Open → In Progress with `record start`.
4. Record substantive outcomes with `record comment --message`. Comments are immutable; revise a non-Done Record's canonical content with `record edit --body`.
5. Complete In Progress work with `record done`. Completion Resolution is optional free text, not a required slug. Complete a parent only after its children are Done.

Specs remain Open while planning; validated `record start` authorizes child execution only after the complete persisted plan passes validation. Structural Task/prerequisite/root-configuration edits are initially restricted after start. Upgraded In Progress Specs are revalidated, not grandfathered. Open → In Progress → Done remain the three lifecycle statuses.

`record show` gives the open Finding count and the current verdict per Check name. Checks and Findings are optional notes on any Record; they never refuse a move. Record a review as one Check per review and one Finding per problem:

```sh
forge record check add 44 --name 'Review Implementation' --verdict fail --message 'Two problems; see Findings' --author reviewer
forge record finding raise 44 --message 'Empty input panics' --author reviewer
forge record finding resolve 3 --message 'Fixed in 1a2b3c4'
```

`record list --status open` is a Workspace-local inventory, not a readiness guarantee. `ready` lists exactly the Open Records `start` would accept: every direct prerequisite is Done and the parent Spec is not Open. Add `--planning`, `--include-hitl`, or `--blocked` as needed; with `--json`, `blocked_by` lists unfinished prerequisites and `open_parent_spec` names an Open parent Spec. Cross-Workspace scope, membership, dependency and provenance changes are rejected. This CLI does not expose `next` or store-management commands. If a required capability is absent, report that gap rather than inventing a command or editing persistence directly.

## Operators

Setup hooks and destructive worktree actions are operator responsibilities. Inspect command help and persisted evidence before acting.

Forge owns managed local worktrees. It runs no `git fetch` and no `gh`; pushing
branches and opening PRs is left to agents and operators. Integration and recovery
remain operator responsibilities; never edit Forge persistence by hand.
