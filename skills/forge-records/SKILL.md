---
name: forge-records
description: Track work in forge-records through its CLI - finding and registering Projects, Records and their lifecycle, claiming and finishing Tasks, ready work, Checks and Findings - and work a Task in a Managed Worktree together with forge-workspaces. Use when asked to plan, claim, start, finish or review tracked work, to find ready work, to register a Project in forge-records, or to work a Task in its own worktree.
---

# forge-records

forge-records is a tracker. It stores Records, their Relationships, lifecycle, Comments, Checks, Findings and Update Log, and each Task's Checkout: where its work happens. Every change is an explicit command; it starts nothing by itself, and it runs no git and touches no folder.

For flags, add `--help` to a command. For a whole area, use recursive help; use the full tree only for broad discovery:

```sh
forge-records record list --help
forge-records help record --all
forge-records help --all
```

If `forge-records` or a command you need is missing, stop and ask for it to be installed or updated. Never invent a command or edit its files by hand.

Every command takes `--json` and then prints one JSON object on standard output. Read it by key.

In text for people, write a Record's type and number, with its title at the first mention: `Spec 42 (Typed record ids)`, then `Spec 42`.

## Find the Project before writing

forge-records is one board, the same from every folder. A Record's id is enough: `forge-records record show 44` finds it from anywhere. A Project is named by its Project Id, such as `forge`, and forge-records never works one out from the current folder. Find the id in this order:

1. The user, your Instructions or the Record you work from names it.
2. Where forge-workspaces is in use, `forge-workspaces here --json` gives it as `.project.id` inside a Repository or a Managed Worktree. Elsewhere in a Workspace, such as at its root, there is no `project`: run `forge-workspaces project list --json` and take the Project whose Repository the work is about.
3. Else ask. A folder name or a git remote is no Project Id.

Then check that forge-records has it:

```sh
forge-records project list --json
```

If it is missing from `projects`, [register it](#register-a-project).

**State the scope every time.** `record open --type <type>` opens a Record of any type, and takes either `--project` or `--no-projects`. A Record opened with `--no-projects` never gains a Project. Use `--no-projects` only for work deliberately outside every Project:

```sh
forge-records record open --type task --project forge --body -
forge-records record open --type initiative --no-projects --body -
```

A child opens with `--under <parent-id>` instead. It takes its parent's whole Project Scope, or the part of it you name with `--project`, and is linked to its parent at once:

```sh
forge-records record open --type task --under 42 --body -
```

`--kind` names the link's Kind only when the Board allows the pair through two, which the refusal `ambiguous-kind` tells you.

**Filter by Project when reading** the board, or you see every Project's work:

```sh
forge-records record list --project forge --status open --json
forge-records ready --project forge --json
```

`--project` keeps the Records whose Project Scope includes that Project, and `--no-projects` only the Projectless ones. Leave both out only when the whole board is meant.

## Kinds of Record

The types and the Kinds of link come from the Board's Record Scheme, so a Board may have others than these, and `forge-records scheme show` lists them. These are the types every Board starts with:

- Spec: exactly one Project; may parent Tasks. While Open it is a draft and its Tasks cannot start. Tasks can be added while it is Open or In Progress; no Record gains a child once Done.
- Initiative: coordinates work, with zero or more Projects; Specs and Wayfinders join it with `part-of` without becoming children.
- Wayfinder: zero or more Projects; may parent Tasks and Grillings.
- Task: work, standalone or under a Spec or Wayfinder, with at most one Project. A Spec's Task takes its Project; under a Wayfinder of several Projects, name one with `--project`.
- Grilling: human-in-the-loop leaf, opened only under a Wayfinder; takes its Project Scope or a nonempty part of it.
- Generic Record: an explicit Project Scope, possibly deliberately empty; may open under a Generic Record or a Task.

The Record Body holds the Markdown work content, including research, prototype and review deliverables; its first line with text, without heading marks, is the title. `record open` and `record edit` take `--body -` to read it from standard input.

A child's parent can change after it opens only if the Scheme Version that decides the link marks the pair `relink = true`; else `record relate` and `unrelate` are refused with `link-at-open-only`. That version is the one both Records are on, or the later of the two: `record show` gives each Record's, and `forge-records scheme show default@1` prints one. On `default@1` a Generic Record's parent can change, through `--kind child-of` and at any status, though a Done Record gains no child; a Task's or Grilling's never does.

When a Record turns out to concern another Project, as a Wayfinder's work can, add it while the Record is Open or In Progress, then open the new Project's Task under it:

```sh
forge-records record project add 43 life-engine
```

It changes only that Record. `scope-mismatch` names the parent or prerequisite that lacks the Project, and lists what to do first, such as reopening that Record and adding the Project to it. If no steps would work while the Records stay linked, it says to open another Record instead. `project-count` and `record-projectless` mean the Record can't take it: open another Record.

Undo a mistaken addition with `remove`:

```sh
forge-records record project remove 43 life-engine
```

Here `scope-mismatch` names a child or waiting Record that has the Project: while it does and is linked, even Done, the Project stays. `last-project` means a Record keeps at least one. To correct a Done Record, reopen it, change its scope and finish it again.

## Register a Project

You may register a Project whose id the user confirmed. An id that forge-workspaces already links is confirmed.

1. Read `forge-records project list --json`. If the same body of work may be there under another id, ask which id is meant.
2. Without a confirmed id, propose a short one, such as `forge`, and wait for the user to confirm it. It can never be renamed, and every Tool the user names this Project in uses the same id.
3. Register it. Leave out `--remote-url`, an optional label, unless the user gave one:

   ```sh
   forge-records project add forge --json
   ```

Repeating the same add is safe (`added: false`). `project-exists` means the id is registered with another Remote URL: if it is the same Project, use it as it is; else ask for another id. `invalid-id` states the id rule; `factory/forge` breaks it.

This registers it in forge-records alone. To link its Repository in forge-workspaces too, follow the `forge-workspaces` skill.

## Records and their lifecycle

Read a Record, its Comments and its Update Log before changing it:

```sh
forge-records record show 44 --json
forge-records record comments 44
forge-records record updates 44
```

A Record is Open, In Progress or Done. Only two things refuse a move: `start` is refused while any direct prerequisite is unfinished or the parent is an Open Record of a Draft Type (a Spec on `default@1`), and `done` is refused while any child is unfinished. Neither has an override.

- **Prerequisites.** Waits-For is the only prerequisite link; `--to` names the prerequisite. It changes only while the waiting Record is Open.

  ```sh
  forge-records record relate 49 --kind waits-for --to 44
  ```

- **Provenance.** `generated-by` records which Record a new one came from, not a prerequisite or parent. Relate it right after opening, while the new Record is Open:

  ```sh
  forge-records record relate 49 --kind generated-by --to 42
  ```

- **Body.** Revise an Open or In Progress Record's content with `record edit --body`. Comments never change; post outcomes and decisions with `record comment --message`.
- **Done.** `record done` completes from Open or In Progress. `--message` is the Completion Resolution: optional from In Progress, required from Open, where it explains why the work was skipped or finished elsewhere. Complete a parent only after its children are Done.
- **Reopen.** `record reopen --message` returns an In Progress or Done Record to Open; the old resolution moves to the Update Log. Reopening a Done Record is refused while its parent is Done. To add a prerequisite found mid-work, reopen, then relate.

## Claim and finish a Task

forge-records stores no owner. Your claim is a successful `start`, followed by a Comment saying who holds the work:

```sh
forge-records record start 44
forge-records record comment 44 --message 'Claimed by the implementer agent, working in task/44'
```

A refused `start` (`invalid-status-transition`, `dependencies-not-done`, `parent-draft-open`) means the Task is already In Progress or not ready: leave it and report back. When the work the Task defines is finished, mark it Done with a short resolution:

```sh
forge-records record done 44 --message 'Final commit 1a2b3c4 on task/44'
```

When whoever gave you the work wants to review it first, leave the Task In Progress and post a Comment saying it is ready for review.

## Ready work

`ready` lists exactly the Open Records that `start` would accept: every direct prerequisite is Done and the parent is not an Open Record of a Draft Type (a Spec on `default@1`). It does not follow chains, and it starts nothing.

```sh
forge-records ready --project forge --json
forge-records ready --project forge --blocked --json
```

Add `--planning` for Specs, Wayfinders and Initiatives, `--include-hitl` for Grillings, and `--blocked` for what can't start yet. `record list --project forge --status open` is an inventory, not a readiness guarantee.

## Checks and Findings

Checks and Findings are optional notes on any Record, at any status. They never refuse or change a move: `done` succeeds with open Findings or a failing Check and prints one line saying so. `record show` gives the open Finding count and the current verdict per Check name.

- **Check:** a name, a `pass` or `fail` verdict and text. The newest Check of a name is current; to check again, add another with the same name. Delete one only when it was added by mistake.
- **Finding:** one problem, Open or Resolved. Resolve or reopen it with an explanation. Findings are never deleted.

Record a review as one Check per review and one Finding per problem. The review criteria live in the review skills; forge-records only holds the result.

```sh
forge-records record check add 44 --name 'Review Implementation' --verdict fail --message 'Two problems; see Findings' --author reviewer
forge-records record finding raise 44 --message 'Empty input panics' --author reviewer
forge-records record finding resolve 3 --message 'Fixed in 1a2b3c4'
forge-records record finding list 44 --open
```

## Work a Task in a Managed Worktree

**Required skill: `forge-workspaces`**, for this section only. Resolve it through your available skills and follow it for `create`, its states, reruns and removal. If it is unavailable, stop and ask the user to install it with `npx skills add albizures/forge --skill forge-workspaces`.

The Task's Record Identifier is the Worktree Id. Run these steps in order:

1. Claim the Task with `forge-records record start <id>`, as above. If it is refused, stop and report; build nothing.
2. Find the Project. `.project_scope` in `forge-records record show <id> --json` is a plain list of Project Ids, for a Task at most one: `["forge"]`. If it is empty, ask which Project is meant; never guess.
3. Create the worktree with that Project Id, the Task's id, and the branch from [Where a Task's code starts](#where-a-tasks-code-starts). A new branch needs `--base`:

   ```sh
   forge-workspaces worktree create forge 44 --branch task/44 --base main --json
   ```

4. Record it as the Task's Checkout, with the path from `.worktree.path` in step 3's answer:

   ```sh
   forge-records checkout set 44 /home/me/work/factory/.forge-workspaces/forge/44 --json
   ```

Then work in that path, only once `.worktree.state` is `ready`.

- Steps 3 and 4 never change. If one fails, fix the cause and run it again; both are safe to repeat. Rerun `create` **without `--base`**: with it, a `ready` worktree is refused with `branch-exists`.

  ```sh
  forge-workspaces worktree create forge 44 --branch task/44 --json
  ```

- Never undo step 1: don't reopen the Task because step 3 or 4 failed.
- A `hook-pending` worktree is retried by rerunning `create` as above. A Setup Hook you can't fix goes to the Operator, as the `forge-workspaces` skill says.
- `checkout-exists`: the Task already records another folder. Ask before replacing it with `--replace`.

Starting inside an existing worktree, `forge-workspaces here --json` gives `.worktree.id`, the Worktree Id, which is the Task's Record Identifier: read the Task with `forge-records record show <id>`.

When the Task is Done and its branch is pushed, remove the worktree. The Task keeps its Checkout as the record of where its work was done:

```sh
forge-workspaces worktree remove forge 44 --json
```

Clear the Checkout only when you drop the worktree before the Task is Done, so an open Task never points at a folder that's gone:

```sh
forge-records checkout clear 44
```

Neither Tool runs `git fetch` or `gh`; pushing branches and opening PRs is yours to do.

### Where a Task's code starts

forge-records stores no branch or base; the Bodies, resolutions and Comments carry them. In a Task chain:

- Use the branch `task/<id>` unless the Body or the user names another.
- Start from the predecessor's branch, as named in your Body or its resolution. Start from the plan's starting branch instead when that branch already contains the predecessor's final commit or its PR was merged, including by squash.
- If the predecessor changed no code, start from whatever the Task before it gives.
- If the branch is missing and nothing shows a merge, or the branch does not contain the recorded final commit, ask before starting.
- Your Completion Resolution gives the final commit, says if no code changed, and names the branch if it is not `task/<id>`.

## Failures

A failure prints `forge-records: <word>: <message>` on standard error, maybe with a `hint:` line naming a command; with `--json`, the word is also in `.error.word`. Most words are refusals: follow the rules above, or the hint. These need more:

- `usage`: wrong arguments. Check `--help`.
- `daemon-unavailable`, `version-mismatch`, `unsupported`: stop and tell the Operator. `daemon-unavailable` is theirs to fix, with `forgeup start records`; never start a daemon yourself.
- `unknown`, or a `daemon-unavailable` that says the operation may have completed: it may or may not have happened. Check with `record show` or `record updates` before running it again.

## Left to the Operator

Ask the Operator, naming the command, rather than running any of these:

- removing a Project from the board, `forge-records project remove <project-id>`, or changing its Remote URL, `forge-records project edit <project-id> --remote-url <url>` or `--clear-remote-url`;
- the worktree actions the `forge-workspaces` skill leaves to them: Setup Hook edits, forced removal and `recover`;
- starting, stopping and upgrading either daemon, through forgeup.

If a capability you need is absent, report the gap rather than inventing a command.
