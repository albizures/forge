# Broker

For the Operator: the person who runs the broker on a machine. Agents learn it from the
[broker skill](../skills/broker/SKILL.md), which `broker guide` also prints. Terms are in its
[glossary](../crates/broker/CONTEXT.md).

The broker carries Messages between the Claude Code and Pi sessions of one user on one machine, and
starts new ones in herdr tabs. It is one binary and one daemon, independent of Forge and Forgeup.
The daemon runs as a systemd user service on Linux. No other command starts it, and it starts no
work, prompts nobody and runs no loop of its own.

Everything is kept in `~/.local/share/broker/`: the socket, a lock, the database `broker.sqlite3`
and `backups/`. `XDG_DATA_HOME` is ignored.

Run the commands here in a shell of your own. `broker daemon install` and `broker daemon restart`
refuse when `AI_AGENT` is set, as it is in an agent's shell.

## Install

From a clean checkout of `main` of the Forge repository, with the Rust version in
`rust-toolchain.toml`:

```sh
git status --short --branch
cargo install --locked --path crates/broker --root ~/.local
command -v broker
broker daemon install
broker daemon status
```

- The first command must show `main` and no changed files. The binary records its commit, by which
  `broker daemon restart` later recognizes its own daemon, so build it from a Git checkout.
- The third must print `~/.local/bin/broker` in full, since the unit gets the absolute path of the
  binary that runs `broker daemon install`. Otherwise put `~/.local/bin` first on the `PATH`.
- `broker daemon install` writes `~/.config/systemd/user/broker.service`, enables and starts it. It
  is safe to rerun. It refuses a unit it did not write: look at that file, move it away, and install
  again.
- A user service starts at login. To have it start at boot, turn lingering on once, with
  `loginctl enable-linger`.
- `broker daemon status` shows the build of the command and of the daemon, or why none is reached.

To give agents the skill, copy `skills/broker` to the skill directories of their accounts. A spawned
agent needs none, since it is told to run `broker guide`.

Change the service with `systemctl --user edit broker`, which writes a drop-in; the unit itself is
replaced by the next install. This one logs more, once the service is restarted:

```ini
[Service]
Environment=BROKER_LOG=debug
```

`BROKER_LOG` is `off`, `error`, `warn`, `info` (the default), `debug` or `trace`. The log goes to the
journal, and holds IDs, Names, sizes and results, never Bodies, Instructions, native arguments or
environment values:

```sh
journalctl --user -u broker
```

For development, `broker daemon run` runs a daemon in the foreground. Give it a directory of its own,
and its socket to the commands in another shell:

```sh
broker daemon run --dir /tmp/broker
export BROKER_SOCKET=/tmp/broker/broker.sock
```

## Look and Spawn

```sh
broker agents
broker agents reviewer --retired
broker read c4 --operator
broker read c4 --from 20 --operator
```

- `broker agents` lists who exists. With a Name it adds that Agent's Session history and, for a
  Child, its original native arguments and result. With the UUID of a Spawn, which the `next:` line
  of one whose answer was lost names, it also finds a Child that is still hidden and a Spawn that
  failed.
- Reading as the Operator moves no Read Position. Conversations are not listed for the Operator, so
  it takes a reference such as `c4`.

You may also Spawn an Agent yourself, from a shell in herdr. It prints your Instructions with
`broker instructions`, and cannot reply to you through the broker:

```sh
broker spawn claude --operator --name fixer --cwd /home/a/projects/app <<'EOF'
Fix the failing test in crates/app. Stop when it passes.
EOF
```

- A Spawn that `failed` may leave its tab open; its `next:` line names the pane. The broker closes a tab
  only when it knows that it still holds a bare zsh or bash, and never one that may have run an
  agent.
- A Spawn that is `uncertain` may be running. With `--replace`, the old Agent is already Retired.

## Upgrade

In a clean checkout of `main`:

```sh
git pull --ff-only
cargo install --locked --path crates/broker --root ~/.local
broker daemon install
broker daemon restart
```

- `broker daemon restart` succeeds once a daemon with the commit of this binary answers. Otherwise it
  fails after 30 s and points to the journal.
- A pending `wait` goes on through a restart. If the new version has another protocol number, the
  wait ends with `version mismatch`, and the agent runs it again.
- Between the installation and the restart, commands fail with `version mismatch` if the protocol
  numbers differ.
- A newer daemon moves an older database to its schema at start, forward only, after a checked copy
  in `backups/`. The broker never deletes a backup.
- Copy the skill again if agents have it installed.

## Stop and remove

```sh
systemctl --user stop broker
systemctl --user start broker
```

While it is stopped, commands fail after 5 s, and a pending `wait` after 30 s, with exit code 6. Mail
stays.

To remove it:

```sh
systemctl --user disable --now broker
rm ~/.config/systemd/user/broker.service
systemctl --user daemon-reload
cargo uninstall --root ~/.local broker
```

Then remove what you want of the rest: drop-ins in `~/.config/systemd/user/broker.service.d/`, the
copies of the skill, and `~/.local/share/broker/`, which holds all mail and its backups.

## Back up

Only a migration makes a backup by itself. To make one by hand, stop the daemon, look for a
`broker.sqlite3-journal`, and copy the database:

```sh
systemctl --user stop broker
ls ~/.local/share/broker
mkdir -p -m 700 ~/.local/share/broker/backups
cp ~/.local/share/broker/broker.sqlite3 ~/.local/share/broker/backups/by-hand-2026-12-01.sqlite3
systemctl --user start broker
```

If that journal exists, a transaction was interrupted and the database alone is not whole. Start the
daemon, which undoes that transaction, and begin again. A lost disk loses the backups on it, so copy
them elsewhere too.

## Restore a backup

The daemon refuses to start, and leaves everything untouched, when `broker.sqlite3` is damaged, not a
broker's, of an unknown or newer schema, or missing while backups or a journal of it exist. systemd
then tries again every 5 s. After a failed migration the daemon exits with code 8, and systemd does
not try again. Stop the service, and find out which it was:

```sh
systemctl --user stop broker
journalctl --user -u broker -n 20
```

Restoring is not always the answer:

- A database of a newer schema needs the newer binary: see [Upgrade](#upgrade). To go back instead,
  see [Roll back](#roll-back).
- A failed migration left the database unchanged. The previous binary still runs on it, so roll back
  without restoring.

Restoring loses all mail since the backup was made. Put the present database aside, with its journal
if it has one, and copy your backup into its place:

```sh
systemctl --user stop broker
ls ~/.local/share/broker ~/.local/share/broker/backups
mkdir -m 700 ~/.local/share/broker/aside
mv ~/.local/share/broker/broker.sqlite3 ~/.local/share/broker/aside/
mv ~/.local/share/broker/broker.sqlite3-journal ~/.local/share/broker/aside/
cp ~/.local/share/broker/backups/by-hand-2026-12-01.sqlite3 ~/.local/share/broker/broker.sqlite3
systemctl --user start broker
broker daemon status
```

- Try both `mv` commands, even if the database is missing: a journal that stayed could be applied to
  the restored database. Each fails harmlessly if its file does not exist.
- If `aside` exists from an earlier time, use another name.
- A backup of an older schema is migrated at start, after another backup.
- Tell the agents that run. References given out since the backup will come to mean other
  Conversations, and Agents registered since then no longer exist.

To start with an empty database instead, put `broker.sqlite3` and its journal aside, and everything in
`backups/` too, since no new database is made while backups exist.

## Roll back

Build the older commit, here `1111111`, and start it:

```sh
git switch --detach 1111111
cargo install --locked --path crates/broker --root ~/.local
broker daemon install
broker daemon restart
```

An older binary refuses a database of a newer schema. Rolling back **across a migration** therefore
also takes the backup that the migration made, named `schema-`, the old schema's number and the time,
and loses all mail since. Stop the service before anything else, put the database aside and copy the
backup into its place as in [Restore a backup](#restore-a-backup), but do not start it there: go on
with the commands above. The newer binary, had it started, would have migrated the backup again.

## Accepted limits

- **No proof of identity.** Any process of this user can read an Agent's mail, advance its Read
  Position or reply in its name. Unsetting `AI_AGENT` gets around the refusals meant for agents.
  Keep secrets out of Messages.
- **Spawn can widen permissions and multiply.** If agents may run `broker` without asking, a
  restricted one can start an unrestricted one, and Children can spend tokens until you notice. Keep
  `spawn` off permission allowlists.
- **An idle Agent with no pending `wait` sees its mail only when it next checks.**
- **Spawn needs herdr's protocol 22.** A herdr upgrade past it stops `spawn` until the broker is
  updated. Mail keeps working.
- **Ended can be wrong for a while.** A herdr restore that keeps a Session absent, or a resume in
  another herdr, can make an Agent count as Ended until that Session's next command. After `/clear`
  the old Session counts as Ended although its process lives.
- **A rollback across a migration loses all mail since it. Losing the disk loses all mail.**
- A herdr restart resumes agents without their launch arguments, such as a permission mode. The
  broker neither detects nor repairs this.
- A Pi Parent without `CLAUDE_CONFIG_DIR` spawns Claude into `~/.claude`.
- Native arguments are stored, shown by `broker agents reviewer` and typed into a shell, so they land
  in its history.
- A Claude flag that the broker does not know, and that takes a value, must be given as
  `--flag=value`. A native argument with a control character, such as a line break, makes the Spawn
  `failed`.
- Spawn takes the state of a shell's terminal for a prompt. A startup file that runs a
  line editor or changes the terminal looks the same; the Spawn is then probably `uncertain`. A shell
  that never shows that state makes it `failed`.
- Linux only. On macOS the broker should compile, but it has no installer, and Spawn never sees a
  prompt. On Windows it reports `unsupported`.
