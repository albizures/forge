---
name: spin-off
description: Start a new agent on this machine, briefed with this conversation's context, and leave it working on its own.
argument-hint: "What the new agent should focus on, or a handoff document's path"
disable-model-invocation: true
---

# Spin-off

A spin-off is a new agent that starts from this conversation's context and then carries on by itself, in its own tab, while this session keeps going. You start it through forge-crew and brief it over the broker: this skill needs the `forge-crew` and `forge-broker` skills, by name. If either is missing, stop and tell your user which.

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

## 3. Start and brief the agent

Follow the `forge-crew` skill's "Start one and hand it work", with these choices:

- **Label:** a short slug of the goal, such as `broker-spec`.
- **Folder:** `--cwd` is the folder where the work lives, which may differ from this session's.
- **Place:** leave `--terminal` and `--isolation` at crew's defaults, unless your user named others.
- **The work** (its step 3) is the brief, sent from the file as a plain Message rather than a Request: `forge-broker send c7 < <brief file>`. A spin-off owes this session no Reply, and this session waits for none. Over 16 KiB, send the brief's absolute path instead.

## 4. Report

Tell your user the Label, the Start id, where it runs (the pane, for a herdr tab), the brief's path, and that `forge-crew stop <label>` ends it. Then carry on with this session's work.
