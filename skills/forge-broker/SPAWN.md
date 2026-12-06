# Spawning

```sh
forge-broker spawn claude --name reviewer --cwd /home/a/projects/app -- --model sonnet <<'EOF'
Review the diff of branch feat/x. Ask me if the base branch is unclear. Reply with the problems found, or "none".
EOF
```

- The new agent knows only these Instructions and the broker guide, so leave out how to use the broker and put in everything about the work.
- They are a Request to it: `forge-broker wait` for the Reply. `--no-reply` if you need none.
- After `--` come the vendor's own flags (`claude --help`, `pi --help`). Write `--flag=value` for a flag that is refused because of its value. They are stored and land in shell history: no secrets.
- Permissions: give it no wider a mode than yours unless your user said so. With no flag it uses its account's default, and may stop at a prompt nobody sees.
- It uses the account in your `CLAUDE_CONFIG_DIR` or `PI_CODING_AGENT_DIR`, else that vendor's default; the output names it. `--config-dir` gives another.
- It stops when its work ends and its tab stays open. You neither supervise nor close it.
- `spawn` can start an agent with wider permissions than yours, so it stays off permission allowlists.

| Result | Exit | Meaning | Do |
|---|---|---|---|
| `started` | 0 | Its session was seen, not that it read its Instructions | Wait for the Reply |
| `refused` | 1 | A check failed before anything was opened | Read the reason. Trusting a directory, or `--skip-trust-check`, is your user's decision |
| `failed` | 1 | Nothing was started and no record is kept | Look at the pane that `next:` names, if any: its tab may be open |
| `uncertain` | 7 | It may be running; with `--replace`, the old Agent is already Retired | Look at the pane named, and at `forge-broker agents reviewer`, before any other Spawn of this work |
