# To Tasks

Break a published Spec into a **Linear Task Plan**: tracer-bullet Tasks in one chain, each Waits-For the one before. The request authorizes creating the Tasks and starting an Open Spec; no further approval is needed. Working the Tasks is a separate workflow.

Examples use illustrative IDs and selectors; substitute inspected values. A Record Identifier alone never selects a Workspace: run every command where the same Workspace Marker selects it, or add the same `--workspace` to each, as the `forge-records` skill says.

## 1. Read the Spec and its Tasks

Resolve the Spec from the request or unambiguous conversation context. Select the Workspace as the `forge-records` skill says, then read the Spec, its Comments, Update Log and child Tasks with their relationships:

```sh
forge-records record show 42 --json
forge-records record comments 42
forge-records record updates 42
forge-records record list --project factory/forge --type task --json
```

Confirm the Spec's single Project and its direct children, Done Tasks included. If the target or scope is ambiguous, ask before writing. Return material contradictions or missing decisions to grilling rather than redefining the outcome.

Choose the branch by what you find:

- **Done Spec**: refuse. It takes no new Tasks; tell the user that `forge-records record reopen <id> --message <reason>` returns it to Open if the plan must grow.
- **No Tasks** (Open or In Progress): plan the whole Spec.
- **Has Tasks**: add to the plan only when the user asked for that; otherwise report the existing Tasks and ask. When adding, read every existing Task. They must form one chain: one first Task, and each other Task Waits-For exactly the one before it. If they do not, stop and ask. Find the chain's **last Task**, even a Done one, and what the Spec still needs that no Task covers.

## 2. Settle the starting branch

The plan's **starting branch** is where the first Task's code starts, such as a feature or release branch. Settle it from explicit context and repository observations; the default branch is not an implicit choice. Resolve ambiguity with the user before creating Tasks. When adding to a plan, keep the branch its first Task names.

## 3. Explore and draft the plan

Use the Spec and conversation as authority. If you have not already, explore the codebase to understand its current state; use the domain glossary vocabulary and respect ADRs in the area you're touching. Look for prefactoring that makes the work easier: "Make the change easy, then make the easy change."

Break the work into **tracer-bullet** Tasks:

<vertical-slice-rules>

- Each slice cuts a narrow but COMPLETE path through every layer (schema, API, UI, tests): vertical, NOT a horizontal slice of one layer
- A completed slice is demoable or verifiable on its predecessor's result
- Each slice is sized to fit in a single fresh context window
- Any prefactoring comes first

</vertical-slice-rules>

**Wide refactors are the exception to vertical slicing.** A **wide refactor** is one mechanical change (rename a column, retype a shared symbol) whose **blast radius** fans across the whole codebase, so no vertical slice can land green. Sequence it as **expand–contract** within the chain: expand (add the new form beside the old so nothing breaks), then one Task per migration batch sized by blast radius (per package, per directory), then contract (delete the old form once no caller remains). Each Task starts from its predecessor's commits; if a batch cannot stay green alone, say so in its Body and promise green only at the final integration and verification Task.

Plan shape:

- **Every Task joins the one chain**, including research, review and verification Tasks that read code without changing it. Each Task Waits-For the one before it.
- For code changes, end with an integration and verification Task unless the user explicitly opts out. Required release or handoff work comes after it.
- Add other Waits-For links only for prerequisites outside the Spec. Parallel work is the user's call: they remove links by hand after planning.
- Describe deliverables in ordinary Task Bodies; there are no Task-kind flags.
- Assign proposed glossary and ADR changes to their owning slices.
- **When adding**: draft only what is missing. Existing Tasks stay exactly as they are, never edited or deleted. The first new Task Waits-For the chain's last Task.

Each Body gives a descriptive outcome, context and settled decisions, scope boundaries, numbered Spec criteria, observable acceptance checks, and how to verify. It names its predecessor's ID and branch; the first Task's Body names the plan's starting branch instead. Every Task uses the default branch `task/<id>`; another branch is the user's choice. Avoid file paths and code snippets that go stale, unless a prototype snippet encodes a decision more precisely than prose (state machine, schema, type shape).

Finish drafting when every Spec criterion and domain change is covered and the plan is one chain with one first Task.

## 4. Publish in order

Create each Task under the Spec with its Markdown Body on stdin:

```sh
forge-records task under-spec --spec 42 --body - --json
```

Use the returned IDs, even when non-consecutive; never assume `N-1`. Link each Task to the one before it before creating the next. For example, if the previous Task is 44 and the new one returned 49:

```sh
forge-records record relate 49 --kind waits-for --to 44
```

A Body names its predecessor's branch, so write it after you know that ID. On any failed write or unexpected child, stop. Report the exact created IDs, links and the operations left undone. Leave the Spec as it is; do not retry creation blindly or repair through this mode.

## 5. Read back, start and report

Read every Task and its relationships. Verify the Spec's exact children, criterion coverage, and the single Waits-For chain without forks:

```sh
forge-records record show 44 --json
forge-records record show 49 --json
```

If the Spec is Open, start it once the plan matches; its Tasks become startable as their prerequisites finish:

```sh
forge-records record start 42
forge-records record show 42 --json
```

An In Progress Spec stays as it is. Report the ordered Task IDs, their links, the starting branch and the Spec status. Stop: working the Tasks, preparing worktrees and opening PRs belong to other workflows.
