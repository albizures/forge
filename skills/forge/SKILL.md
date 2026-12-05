---
name: forge
description: "Track work in Forge through its CLI: scope, Records, claiming and completing Tasks, ready work, Checks and Findings, and managed worktrees."
---

# Forge workflow

Forge is a tracker. It stores Records, their Relationships, lifecycle, Comments and Update Log, and Task worktrees. Every change is an explicit command; Forge starts nothing by itself.

## Select the CLI and endpoint

Use the installed `forge`. When the task identifies an operation, inspect that subcommand's `--help` directly. For discovery within a known area, use recursive subtree help; use full recursive help only for broad discovery:

```sh
forge record list --help
forge help workspace --all
forge help --all
```

If the CLI or a required operation is missing, stop and request installation or an update. Switching to a source-built CLI is a separate, explicit Forge-development action.

Every command that reaches the daemon needs its endpoint: `FORGE_SERVER_URL` or `--server-url` (the flag wins). With neither, `forge` fails with "no Forge daemon endpoint"; ask the human for the endpoint rather than guessing one.

## Establish scope before writing

```sh
forge here
```

Select the Forge Workspace explicitly with `--workspace` or infer it from canonical client cwd. Inside a Task's managed worktree, Forge selects that Task's Project. Outside registered roots, use an explicit Workspace or qualified Project selector; bare Record IDs do not select a Workspace. Confirm the intended Project before creating project-scoped work. If it cannot be determined, ask the human to select or register it. Creation commands require explicit Project or parent arguments; `here` does not supply creation scope. Use a scope-free generic Record or standalone Task only when work is deliberately outside a Project.

- Spec: exactly one Project; may parent Tasks. While Open it is a draft and its Tasks cannot start. Tasks can be added while it is Open or In Progress, not once Done.
- Initiative: Workspace-owned coordination Record with zero or more Projects; Specs and Wayfinders may attach to it without becoming children.
- Wayfinder: zero or more Projects in one Workspace; may parent Tasks and Grillings.
- Task: leaf work, standalone or under a Spec or Wayfinder. A Spec Task inherits its Project; a Project-scoped Wayfinder Task selects exactly one of its Projects; a Projectless Wayfinder Task stays Projectless.
- Grilling: human-in-the-loop leaf child of a Wayfinder; inherits its Project Scope unless a non-empty subset is selected.
- Generic Record: explicit Project Scope, including deliberately empty scope.

The Record Body holds the Markdown work content, including research, prototype and review deliverables. Creation takes `--body -` for stdin; the heading is the title. Scope and parent membership are fixed when opened.

## Records and their lifecycle

Read a Record, its Comments and its Update Log before changing it:

```sh
forge record show 44
forge record comments 44
forge record updates 44
```

A Record is Open, In Progress or Done. Only two things refuse a move: `start` is refused while any direct prerequisite is unfinished or the parent Spec is Open, and `done` is refused while any child is unfinished. Neither has an override.

- **Prerequisites.** Waits-For is the only prerequisite link; `--to` names the prerequisite. It changes only while the waiting Record is Open. `generated-by` records provenance, not a prerequisite or parent.

  ```sh
  forge record relate 49 --kind waits-for --to 44
  ```

- **Body.** Revise an Open or In Progress Record's content with `record edit --body`. Comments are immutable; post outcomes and decisions with `record comment --message`.
- **Done.** `record done` completes from Open or In Progress. `--message` is the Completion Resolution: optional from In Progress, required from Open, where it explains why the work was skipped or finished elsewhere. Complete a parent only after its children are Done.
- **Reopen.** `record reopen --message` returns an In Progress or Done Record to Open; the old resolution moves to the Update Log. Reopening a Done Record is refused while its parent is Done. To add a blocker found mid-work, reopen, then relate.

## Claim and finish a Task

Forge stores no owner. Your claim is a successful `start`, followed by a Comment saying who holds the work:

```sh
forge record start 44
forge record comment 44 --message 'Claimed by the implementer agent in the forge worktree for 44'
```

A refused `start` means the Task is already In Progress or not ready: leave it and report back. When the work the Task defines is finished, mark it Done with a short resolution:

```sh
forge record done 44 --message 'Final commit 1a2b3c4 on feat/forge-44'
```

When whoever gave you the work wants to review it first, leave the Task In Progress and post a Comment saying it is ready for review.

## Ready work

`ready` lists exactly the Open Records that `start` would accept: every direct prerequisite is Done and the parent Spec is not Open. It does not follow chains.

```sh
forge ready
forge ready --blocked --json
```

Add `--planning`, `--include-hitl` or `--blocked` as needed. With `--json`, `blocked_by` lists unfinished prerequisite IDs and `open_parent_spec` names an Open parent Spec. `record list --status open` is an inventory, not a readiness guarantee.

## Checks and Findings

Checks and Findings are optional notes on any Record, at any status. They never refuse or change a move: `done` succeeds with open Findings or a failing Check and prints one line saying so. `record show` gives the open Finding count and the current verdict per Check name.

- **Check:** a name, a `pass` or `fail` verdict and text. The newest Check of a name is current; to check again, add another with the same name. Delete one only when it was added by mistake.
- **Finding:** one problem, Open or Resolved. Resolve or reopen it with an explanation. Findings are never deleted.

Record a review as one Check per review and one Finding per problem. The review criteria live in the review skills; Forge only holds the result.

```sh
forge record check add 44 --name 'Review Implementation' --verdict fail --message 'Two problems; see Findings' --author reviewer
forge record finding raise 44 --message 'Empty input panics' --author reviewer
forge record finding resolve 3 --message 'Fixed in 1a2b3c4'
forge record finding list 44 --open
```

## Worktrees

`worktree create` makes one checkout per Task at `<workspace>/.forge/worktrees/<project>/<id>`, for an Open or In Progress Task with exactly one Project. The branch defaults to `feat/forge-<id>`. An existing branch is checked out as it is, without `--base`; a new branch needs `--base`, the commit or branch it starts from.

```sh
forge worktree create 44 --base feat/forge-43
forge worktree info 44
```

If `create` fails, its error carries Git's text and the end of the Setup Hook's output. Fix the cause and run `create` again: it reruns the hook in a valid checkout and deletes nothing.

`worktree remove` refuses a dirty checkout, a HEAD not contained in any remote-tracking branch, or a Task that is In Progress. Push your work and finish the Task before removing. Branches are never deleted. `worktree list` shows every checkout with its Record status and safety; `worktree doctor` reports problems without repairing them.

Forge runs no `git fetch` and no `gh`; pushing branches and opening PRs is yours to do.

### Where a Task's code starts

Forge stores no branch or base; the Bodies, resolutions and Comments carry them. In a Task chain:

- Use the default branch `feat/forge-<id>` unless the user names another.
- Start from the predecessor's branch, as named in your Body or its resolution. Start from the plan's starting branch instead when that branch already contains the predecessor's final commit or its PR was merged, including by squash.
- If the predecessor changed no code, start from whatever the Task before it gives.
- If the branch is missing and nothing shows a merge, or the branch does not contain the recorded final commit, ask before starting.
- Your Completion Resolution gives the final commit, says if no code changed, and names the branch if it is not the default.

## Left to the operator

Setting or clearing a Project's Setup Hook, forced worktree removal (`worktree remove --force`), and adopting an unclaimed checkout with `worktree recover` are operator actions. Read a hook with `project setup-hook show` when a create fails. Never edit Forge persistence by hand; if a required capability is absent, report the gap rather than inventing a command.
