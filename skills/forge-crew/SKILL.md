---
name: forge-crew
description: Start, check and stop other coding agents through the forge-crew CLI, and hand them work over the broker. Use when your user or your Instructions ask you to start another agent, bring up a Roster, see whether an agent you started is still running, or stop one.
---

# Crew

forge-crew starts Claude Code and Pi agents in a herdr tab or headless, on this machine or in a workshop, and records each Start. It knows nothing about the broker: what a new agent does first is whatever prompt you give it. For flags, add `--help` to a command.

**Only when asked.** Start or stop an agent only when your user or your Instructions ask for it. Never to retry, to get more done, or because one seems stuck: tell your user instead.

## Start one and hand it work

Three steps: start it with the hello prompt, wait for its hello, then send the work as a Request.

**1. Start.** Fill in `<label>` (short, lowercase; also its tab label) and `<you>` (your broker Name, from `forge-broker inbox`):

```sh
forge-crew start claude --label reviewer --cwd /path/to/app --prompt-file - -- --model sonnet <<'EOF'
Run `forge-broker register --name reviewer`. If that Name is taken, run `forge-broker register` and use the Name it gives you.
Then send <you> a new Message, not a Request:
  forge-broker send <you> <<'X'
  hello: label reviewer
  X
Then wait for your work: `forge-broker wait --timeout 30m`, read it, and do it.
EOF
```

- The prompt says how to join the broker; the work itself comes in step 3, so you can ask questions about it in the same Conversation.
- Write every command you give it in full, with no `$VAR`, `$(…)` or unquoted heredoc (`<<X`): its permission check asks a person about those even when `forge-broker` is allowed, and nobody may be there to answer. Put the Label in the text yourself.
- `start` prints the Start id (`s12`) and its State, with the Place: `s12 started in a herdr tab, pane …`. `failed` (exit 1): nothing runs; read the reason. `uncertain` (exit 7): it may run; `forge-crew show s12` before anything else, never start it again blind.
- After `--` come the vendor's own flags (`claude --help`, `pi --help`). They are stored, shown, and land in shell history: no secrets.
- **Permissions:** give it no wider a mode than yours unless your user said so. With no flag it uses its account's default and may stop at a prompt nobody sees. Since `start` can widen permissions, it stays off permission allowlists.
- `--terminal headless` runs the Kind's one-shot mode with output in `forge-crew logs s12`; it ends when its work is done. Use a herdr tab for anything that should wait for Messages. A headless agent gets no hello steps: see [Headless](#headless).
- `--isolation workshop:<name>` starts it in a workshop your user made. If crew refuses, show your user the fix it prints; never run `workshop` commands yourself. Setting a workshop up is your user's: crew's README, "Turning on Isolation".

**2. Wait for the hello.** `forge-broker wait --timeout 30m` (no target: any mail), as in the forge-broker skill (background on Claude Code, foreground on Pi). The hello opens a new Conversation, say `c7`, from the Child's Name. On timeout, see [Waiting](#waiting).

**3. Send the work** as a Request in that Conversation, with everything it needs to know about the work and nothing about the broker:

```sh
forge-broker send c7 --request <<'EOF'
Review the diff of branch feat/x. Ask me if the base branch is unclear. Reply with the problems found, or "none".
EOF
```

Then wait for the Reply (`c7.2` here).

## Headless

A headless agent runs one turn and ends, so it gets its work in the prompt and sends no hello. Ask it to send its result to you when done:

```sh
forge-crew start claude --terminal headless --label lint --cwd /path/to/app --prompt-file - <<'EOF'
<the work, in full>
When done, run `forge-broker register --name lint` (or `forge-broker register` if that Name is taken) and send <you> your result as a new Message:
  forge-broker send <you> <<'X'
  result from lint: …
  X
EOF
```

Wait as in [Waiting](#waiting), with no target. If it ended without a Message, read `forge-crew logs s12`.

## Waiting

One rule for every agent you started, in a tab or headless, before or after its hello:

1. `forge-broker wait <target> --timeout 30m` (`<target>` is the Request, or none while awaiting the hello).
2. Timed out: `forge-crew show s12`.
   - `started` or `uncertain`: it is still running, or crew cannot tell. Wait again.
   - `ended`, `stopped` or `failed`: it is gone. Its work may be done, half done or untouched: look, then tell your user. Start it again only if they say so.

The broker cannot tell you an agent has gone; only crew can. This holds even if you take Notices: they cannot tell you that an agent has gone.

## The same agent again

`forge-crew start claude --as <principal> --label reviewer` (with the rest as before) gives a new process the same identity, so the broker keeps its Name and history. `forge-crew show s12` names the Principal on its `principal` line. Use it after a crash, when your user asks to resume; it is refused while that identity's agent still runs. In its prompt, tell it to run `forge-broker register` (its token already names it, so it gets its Name back) and say hello again; it can `forge-broker inbox` to see what it owes.

A fresh agent under an old Name is your user's to arrange (the Operator retires the Name first).

## Rosters

A Roster is a TOML file your user keeps, one `[[agent]]` per agent:

```toml
[[agent]]
label = "reviewer"
kind = "claude"
folder = "app"            # relative to this file
flags = ["--model", "sonnet"]
prompt_file = "prompts/reviewer.md"   # or prompt = "…", not both
```

`forge-crew up team.toml` starts each entry whose Label is not Running, and says why it skipped the others. `forge-crew up team.toml --only reviewer` for one entry. A restarted entry comes back as the Principal of its Label's latest Start, so the broker gives it its Name back; `--fresh` makes new identities instead, only when your user asks. `up` never restarts a running agent; to restart one, `forge-crew stop reviewer`, then `up`.

## Check and stop

- `forge-crew agents`: Start id, Label, Kind, Place and State of each Running agent. `forge-crew agents --all` adds the ones that are gone.
- `forge-crew show <label>` (or a Start id): one Start, with its Principal, Place and State, and the reason when it failed.
- `forge-crew stop <label>` (or a Start id): ends the process. Its identity stays: the broker keeps its Name.
- Stop only an agent you started, or one your user names.

| State | Meaning |
|---|---|
| `started` | The Place reports it running (not that it read anything) |
| `uncertain` | It may be running; crew could not tell |
| `failed` | Nothing started; the reason says why |
| `ended` | Seen to stop on its own |
| `stopped` | Stopped by a `stop` |
