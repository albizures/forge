---
Status: accepted
---

# Harness adapters ask the broker for Notices

An idle agent with no pending `wait` sees its mail only when it next checks, so mail can sit unread until a person prompts the agent. The first release accepted that, and left mail hooks and extensions out of scope. This ADR brings them in. The broker ships two adapters, a Claude Code plugin and a pi extension, which run inside the harness, ask the broker for a **Notice** with `forge-broker notices`, and hand it to the **Session** through the harness's own means: a hook's exit code or context, or an extension's message. An idle Session is woken by it; a working one is told between tool calls.

The broker still reaches for nobody. It never starts an agent, types into a pane or calls a harness: it answers a command that an adapter runs. All the logic is in the broker, which keeps a **Notice Position** per Session so that each Session is told of a **Message** once. The adapters keep no record of what was announced. Beyond the process they started, the pi extension holds only a Notice that it was given and could not hand over yet, in memory, until the next chance or the end of the session.

A Notice says who wrote, where and whether it is a Request or a Reply, never the Body. It enters an agent's context unasked, so it carries only what the broker itself knows, and the agent chooses to read.

## Considered Options

- **Typing into the agent's pane** (`send --wake`, through herdr): rejected. It can steer a working agent, join a person's unsent draft or accept a dialog, and reaches only agents in panes.
- **Claude Code channels** (a pushed MCP message): rejected. A research preview that needs a development flag on every launch.
- **Agents always keep a `wait` pending**: rejected. It depends on every agent remembering to, holds a pi agent busy, and makes "is waiting" mean nothing to senders.
- **The adapters keep track of what was announced**: rejected. Each would need its own state and locks, and the two would drift.
- **The Body in the Notice**: rejected. Text from another agent would enter a context that did not ask for it, with no Read Position moved.

## Consequences

- Each open Session with an adapter keeps one sleeping `forge-broker` process while it is idle.
- `notices`, its arguments and its exit codes are an interface to installed adapters, which are upgraded separately. They change only by addition.
- The adapters depend on harness behaviour that can change under them. When one stops working, its agents fall back to checking for themselves, and senders are told that they take no Notices.
- A Participant without an adapter, or running headless, still needs `wait`.
- No Session is told that a Request can no longer be answered. Only `wait` reports that.
