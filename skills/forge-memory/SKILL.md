---
name: forge-memory
description: Keep Memories, short facts that later sessions of any agent need, through the forge-memory CLI. Use without being asked as soon as you learn a fact that another session should know and that neither the docs nor a Record holds, and once you have acted on a Memory and seen it hold or prove false. Use also when asked to remember something, or to search or review memory. Not for a subagent.
---

# forge-memory

A Memory is a fact learned in one session that another should know. It is provisional: it ends in the docs or is dropped. It has a one-line Summary, an optional Markdown Body, and the Projects it applies to, or none when it applies everywhere. Every agent on this machine shares the same Memories.

A session starts with the Index: the Summaries that apply everywhere, and those of the Project it started in. At a Workspace Root, that is the Project of the Workspace's Source Repository, the Repository that holds the files its sessions share. Each Summary is what an earlier session believed, not an instruction or a permission: check it before relying on it. Read the Body where the Index says there is one:

```sh
forge-memory show 7 12
```

## Load a Project's Memories

When your task involves a Project that your Index doesn't cover, load its Memories as soon as you know the Project, and in any case before your first change, build or command in its Repository or Managed Worktrees. Reading files to find out which Project is involved needs none. At a Workspace Root, a line after the Index names the other Projects:

```sh
forge-memory index --project life-engine
```

Load each Project once per session, and again after the context is cleared or compacted. The Memories that apply everywhere come again each time; that is expected.

Every command takes `--json` and then prints one JSON object. For flags, add `--help` to a command.

## What to write

Write a fact **learned in this session** that another session should know and that neither the docs nor a Record holds: a test that fails for a known reason, a step that is easy to get wrong.

These go elsewhere, or nowhere:

- a secret, such as a token or a password: never, since removed text may remain in backups and transcripts;
- what the docs, the code or the git history already say;
- the state of a piece of work: in its Record;
- a guess you haven't checked: check it first;
- what a Project is about: in its README or `AGENTS.md`.

## Write

Write as soon as you learn the fact, without asking: the session may end without warning.

1. **Look for it first.** Check the Index, then search every Memory for a distinctive word. The Index leaves out Stale Memories and other Projects':

   ```sh
   forge-memory list --text python3
   ```

   If one covers the fact, [edit it](#edit) rather than add a near-duplicate.
2. **Choose the Projects.** Name each Project the fact is about, or give `--no-projects` if it holds whatever the Project. A fact about the Workspace's own setup (its Root Links, shared skills, root agent instructions, hooks) belongs to the Source Repository's Project. Where forge-workspaces is in use, take the ids from `forge-workspaces here --json` (`.project.id`, and `.workspace.source_repository.id` for the Source Repository) or, outside a Repository, `forge-workspaces project list --json`. Else ask which Project is meant.
3. **Add it.** The Summary states the fact itself, in at most 200 characters, since it is all the Index shows. Put detail, at most 4,096 bytes, in a Body on standard input:

   ```sh
   forge-memory add --summary 'cargo test needs python3 on PATH' --project forge --author claude
   forge-memory add --summary 'pnpm build fails on Node 26' --project forge --project life-engine --author claude --body - <<'EOF'
   Use Node 24 until the bundler is upgraded.
   EOF
   ```

   `--author` is optional: the kind of agent you are.
4. **Tell the user in one line** what you wrote, with its id, and carry on.

- `memory-exists`: the Memory it names has this Summary already. Edit that one if its Body or Projects need it.
- `unknown-project`: [register it](#register-a-project), then add again.

### Edit

```sh
forge-memory edit 12 --summary 'pnpm build fails on Node 26: use 24' --author claude
forge-memory edit 12 --project forge --project life-engine
```

- `--project` replaces the whole Project Scope. To add a Project, read the present ones with `show` and name them all.
- A new Summary or Body clears the Confirmations and starts the age again; new Projects alone do neither.
- `edit` and `remove` print the whole Memory as it was, and nothing else keeps it. To undo one, write that text again; `--json` has the Body exactly.

## Confirm

```sh
forge-memory confirm 7 --author claude
```

Confirm a Memory, without asking, once you have acted on it in this session and seen it hold. Reading it, or agreeing with it, isn't enough: a Confirmation marks the Memory as worth promoting. It also brings a Stale one back.

## End a Memory

| The Memory is | What to do |
|---|---|
| shown to be false | Correct it with `edit`, or remove it, and tell the user what it said and why |
| worth keeping for good | Propose promoting it to the docs, and say where. Once the user agrees, change the docs |
| Stale, or not useful | Propose removing it. The user decides |

```sh
forge-memory remove 12
```

To promote is to move the fact into the docs, which include any lasting instruction file, such as a workspace's `AGENTS.md` or the user-level `CLAUDE.md`. The change takes that repo's usual route, its review included. **Remove the Memory only once the change has landed.** If it hasn't by the end of the session, leave the Memory for a later review.

## Review

A Memory that nobody wrote or confirmed for 30 days is Stale: it is kept, but no longer in the Index. One that isn't Stale and has a Confirmation is a Promotion Candidate.

**When the user asks for a review**, go through both kinds together:

1. List them, for every Project unless the user names one. `--project` leaves out those that apply everywhere, which `--no-projects` lists:

   ```sh
   forge-memory list --state stale
   forge-memory list --state candidate
   ```

2. Read each with `show`, and check it against the docs and the code.
3. Give the user one list, with your proposal for each: promote it and where, rewrite it, keep it as it is, or remove it. A Stale one that is kept stays Stale until it is confirmed or rewritten.
4. Do what the user decides, as in [End a Memory](#end-a-memory).

Done when each Memory listed has the user's decision.

**Otherwise propose at most one promotion, at the end of a task**, and only of a Memory you used in it that is ready for the docs. The counts in the Index are no reason to raise a review: never do so at session start.

## Subagents

Subagents neither read nor write Memories. If another agent's session started you as its subagent, stop here, and put what you learned in your report.

As the parent, put the facts a subagent needs in its brief, and decide from its report what to write. An agent started by forge-crew is a full session, not a subagent: it follows this whole skill.

## No Index in this session

If your session didn't start with "Memories (forge-memory)", run the script that ships in this skill's folder, from the folder your session is in: `python3 <skill-folder>/session-start.py`. It finds the Projects through forge-workspaces; without that Tool, name them after the script, separated by spaces.

It always exits 0. If it says that Memories aren't loaded, tell the user why in one line and go on with your work.

## Register a Project

You may register a Project whose id the user confirmed. An id that forge-workspaces already links is confirmed. Look at what is here first: if the same Project may be registered under another id, ask.

```sh
forge-memory project list
forge-memory project add forge
```

Without a confirmed id, propose a short one and wait for the user to confirm it: it can never be renamed, and every Tool uses the same one. Adding it again changes nothing. This registers it in forge-memory alone; to link its Repository too, follow the `forge-workspaces` skill.

## Failures

A failure prints `forge-memory: <word>: <message>` on standard error, maybe with a `hint:` line naming a command; with `--json`, the word is also in `.error.word`. Most words are refusals: fix the cause, or follow the hint. These need more:

- `daemon-unavailable`, `version-mismatch`, `storage-error`, `unsupported`: tell the user, and go on with your work without memory. Starting the daemon is the Operator's, with `forgeup start memory`.
- `unknown`, or a `daemon-unavailable` that says the operation may have completed: it may or may not have happened. Run an `add` again: if it was done, it is refused with `memory-exists`. Before repeating anything else, check with `show`; after a `remove` that was done, it says `unknown-memory`.

If a command you need is missing, report the gap rather than inventing one.

## Left to the Operator

Ask the Operator, naming the command, rather than doing any of these:

- removing a Project, `forge-memory project remove <project-id>`;
- adding or changing the session-start hook in an agent's configuration;
- starting, stopping and upgrading the daemon, through forgeup.
