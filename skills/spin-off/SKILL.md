---
name: spin-off
description: Start a new agent on this machine, briefed with this conversation's context, and leave it working on its own.
argument-hint: "What the new agent should focus on, or a handoff document's path"
disable-model-invocation: true
---

# Spin-off

A spin-off is a new agent that starts from this conversation's context and then carries on by itself, in its own tab, while this session keeps going. forge-crew starts it and the broker carries its brief. For flags, add `--help` to a command. When a command prints a `next:` line, follow it.

This skill copies the forge-crew skill's hello hand-off; a change to one belongs in the other.

## 1. Scope the brief

Read the argument, if any:

- **None:** the brief covers all of this conversation's context that bears on the open work.
- **A path to an existing document** (a handoff, a spec, an issue): that document is the brief. Skip to step 3.
- **Anything else:** it is the **focus**. The brief covers that focus and nothing else; leave out other threads of this conversation, even live ones.

## 2. Write the brief

Write it to a new file in the OS temporary directory (`$TMPDIR`, else `/tmp`), not the workspace. The new agent knows nothing but this brief, so it holds:

- **Goal:** what the new agent is to do, and the reason it matters.
- **State:** what is done, what is half done, and where it lives (repo, branch, worktree, folder).
- **Decisions:** what is settled, with its reason, so the new agent does not reopen it.
- **Open questions:** what is still undecided. The new agent asks its user, in its own tab.
- **Pointers:** the specs, issues, ADRs, commits and files that hold the detail, by path or URL. Point at them rather than copying them.
- **Suggested skills:** the skills it should load.

Leave out secrets (keys, passwords, tokens) and personal details. The brief is done when a fresh agent could start the work from it without asking this session anything, and, under a focus, every line bears on that focus.

## 3. Join the broker

Run `forge-broker inbox`; its first line names you. If it says `not registered`, run `forge-broker register --name <you>`, with a short lowercase Name of your own. Your Name is `<you>` below.

## 4. Start the agent

Pick `<label>`: a short lowercase slug of the goal, such as `broker-spec` in the example below; put your own in its place. It is the tab's label and the agent's broker Name. `--cwd` is the folder where the work lives, which may differ from this session's.

```sh
forge-crew start claude --label broker-spec --cwd /path/to/work --prompt-file - <<'EOF'
Run `forge-broker register --name broker-spec`. If that Name is taken, run `forge-broker register` and use the Name it gives you.
Then send <you> a new Message, not a Request:
  forge-broker send <you> <<'X'
  hello: label broker-spec
  X
Then wait for your brief: `forge-broker wait --timeout 30m`, read it, and do the work it describes. Ask your user, in this tab, anything it leaves open.
EOF
```

- Write your `<label>`, in all three places, and `<you>` into the command yourself, and every command in it in full: no `$VAR`, `$(…)` or unquoted heredoc. The new agent's permission check asks a person about those, and nobody may be watching its tab yet.
- Give it no wider a permission mode than yours unless your user said so. Without a flag it uses its account's default.
- Leave crew's Place at its defaults unless your user named another.
- `started`: go on, with its Start id (`s12`). `failed` (exit 1): nothing runs; tell your user the reason. `uncertain` (exit 7): run `forge-crew show s12` and tell your user; never start it again blind.

## 5. Send the brief

1. Wait for the hello: `forge-broker wait --timeout 30m`, run in the background on Claude Code. It names a new Conversation from the agent, say `c7`.
2. `forge-broker read c7`, to mark the hello read.
3. Append this closing line to the brief file, with the real Conversation written in:

   > When the work is done, or you need something from this session, send it into this Conversation: `forge-broker send c7`. Questions for your user go in your tab.

   It keeps the agent's report beside its hello and brief, instead of in a new Conversation.
4. Send the brief as a plain Message, not a Request: `forge-broker send c7 < <brief file>`. A spin-off owes this session no Reply, and this session waits for none. Over 16 KiB, send the brief's absolute path instead.

If the wait times out, run `forge-crew show s12`. `started` or `uncertain`: wait once more. `ended`, `stopped` or `failed`: tell your user, and start it again only if they say so.

## 6. Report

Tell your user the Label, the Start id, where it runs (the pane, for a herdr tab), the brief's path, and that `forge-crew stop <label>` ends it. Then carry on with this session's work.
