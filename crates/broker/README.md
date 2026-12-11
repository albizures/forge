# forge-broker

For the Operator: the person who runs the broker on a machine. Agents learn it from the
[forge-broker skill](../../skills/forge-broker/SKILL.md), which `forge-broker guide` also prints.
Terms are in its [glossary](CONTEXT.md).

The broker carries Messages between the Claude Code and Pi sessions of one user on one machine, and
starts new ones in herdr tabs. It is a Tool of the Forge family, named `broker`, and its program is
`forge-broker`. It depends on no other Tool and on no part of Forge but the
[Tool Contract](../../docs/tool-contract.md). The daemon is `forge-broker daemon run`, kept running
by forgeup or by a supervisor of your own. No other command starts it, and it starts no work,
prompts nobody and runs no loop of its own.

Everything is kept in one directory: the socket `broker.sock`, a lock, the database
`broker.sqlite3`, `backups/` and `set-aside/`, and, if you add them, `config.toml` and the
[Restricted Socket](#restricted-socket) `restricted.sock`. Under forgeup it is the Profile's, by default
`~/.local/share/forge/profiles/default/broker/`. The examples below use that one; for another
Profile or Forge Home, use its `profiles/<profile>/broker/`.

Run the commands here in a shell of your own.

## Install

Set up forgeup once, as in the [README](../../README.md#tool-manager-forgeup). Then, from a clean
checkout of `main` of the Forge repository, with the Rust version in `rust-toolchain.toml`:

```sh
git status --short --branch
cargo build --release --locked -p forge-broker
forgeup install target/release/forge-broker
forgeup pin broker 0.1.0+2222222
forgeup start broker
forge-broker daemon status
```

- The first command must show `main` and no changed files. The binary records its commit, and a
  build with changed files is installed as a dirty one.
- `install` prints the build's key. Pin that key, or any unique prefix of it, here `0.1.0+2222222`.
- `start` returns once the daemon answers with the pinned build. It starts again at login.
- `forge-broker` is forgeup's Tool Shim: it runs the pinned build against the Profile's directory.
  `forge-broker daemon status` shows the build of the command and of the daemon, or why none is
  reached. `forgeup status` shows the same for every Tool.

To give agents the skill, copy `skills/forge-broker` to the skill directories of their accounts. A
spawned agent needs none, since it is told to run `forge-broker guide`.

The log goes to the service manager, and holds IDs, Names, sizes and results, never Bodies,
Instructions, native arguments or environment values:

```sh
forgeup logs broker
```

`FORGE_BROKER_LOG` sets how much is logged: `off`, `error`, `warn`, `info` (the default), `debug` or
`trace`. Under forgeup, add it to `~/.config/environment.d/forge.conf`, where forgeup's setup puts
the service manager's `PATH` (see [Tool Manager: forgeup](../../README.md#tool-manager-forgeup)):

```ini
FORGE_BROKER_LOG=debug
```

Then have the service manager read that file again, and restart the broker:

```sh
systemctl --user daemon-reload
forgeup restart broker
```

## Look and Spawn

```sh
forge-broker participants
forge-broker participants reviewer --retired
forge-broker read c4 --operator
forge-broker read c4 --from 20 --operator
```

- `forge-broker participants` lists who exists. With a Name it adds that Agent's Session history and, for
  a Child, its original native arguments and result. With the UUID of a Spawn, which the `next:` line
  of one whose answer was lost names, it also finds a Child that is still hidden and a Spawn that
  failed.
- Reading as the Operator moves no Read Position. Conversations are not listed for the Operator, so
  it takes a reference such as `c4`.

You may also Spawn an Agent yourself, from a shell in herdr. It prints your Instructions with
`forge-broker instructions`, and cannot reply to you through the broker:

```sh
forge-broker spawn claude --operator --name fixer --cwd /path/to/app <<'EOF'
Fix the failing test in crates/app. Stop when it passes.
EOF
```

- A Spawn that `failed` may leave its tab open; its `next:` line names the pane. The broker closes a
  tab only when it knows that it still holds a bare zsh or bash, and never one that may have run an
  agent.
- A Spawn that is `uncertain` may be running. With `--replace`, the old Agent is already Retired.
- The Child gets whichever of `FORGE_HOME`, `FORGE_PROFILE` and `FORGE_BROKER_DIR` are set where
  `spawn` runs, so its `forge-broker` reaches the same broker. A relative `FORGE_BROKER_DIR` is made
  absolute first.

## Restricted Socket

On `broker.sock`, the broker believes the Session that a caller of this user names. Agents that
reach it through a tunnel, as in a Workshop, all arrive as this user, so that check cannot tell
them apart. For them the broker can open a second owner-only socket, `restricted.sock`, in the same
directory, where every request must carry an Identity Token. It is off unless the directory's
`config.toml` turns it on:

```toml
[restricted]
enabled = true
```

- The daemon reads `config.toml` only at start, so restart it after a change. A missing file means
  it is off. A file that is not TOML, or that has any other key, stops the daemon from starting.
- With it on and no Issuer trusted, the daemon refuses to start, since no token could be accepted.
  Trust an Issuer first, as below, then turn it on and restart.
- A caller sends its token from `FORGE_IDENTITY`, on either socket. The token alone says who it
  is: a Session named in the request is refused, and so is `--operator`.
- A token is refused if it is not a PASETO `v4.public` token signed by a trusted Issuer, if it has
  expired, or if its Principal is Blocked or its Agent Retired. Both identity failures exit 5: a
  missing token on `restricted.sock` is `no identity`, and a token that is refused is
  `token refused` (`participant retired` if its Agent was Retired).
- A token holder registers once, with a Name of its choice or one given to it, and its Agent is
  bound to its Principal for good. Registering again with a token for that Principal, as after a
  restart, takes the same Agent back. It may then send, read, reply, wait and list Agents, and
  nothing else: it never acts as the Operator, continues or replaces another Agent, or trusts or
  blocks anyone.
- On `broker.sock` a token is optional, and a host Session without one is trusted as before. It
  cannot `register --continue` an Agent bound to a token, but `register --replace` still Retires
  that Agent and takes its Name.
- The broker cannot tell that `broker.sock` itself was tunnelled. Keep it out of whatever runs the
  agents, and give them only `restricted.sock`.

The Issuers and Blocked Principals are kept in the database, so a Profile cloned from this one
trusts and blocks the same, and has the same `config.toml`. A restored backup or a rollback brings
back the lists it had.

### Trusted Issuers

The broker keeps, in its database, the Issuers whose Identity Tokens it accepts. Only you manage
them, and each change counts from the next request on, with no restart:

```sh
forge-broker trust add k4.public.AAAA --nickname crew --operator
forge-broker trust list --operator
forge-broker trust remove crew --operator
```

- `add` takes the Issuer's public key, PASERK `k4.public`, and refuses one already trusted or a
  nickname already taken.
- `list` shows each Issuer's key id (`k4.pid`), nickname and when it was added. `remove` takes the
  key, the key id or the nickname. While the Restricted Socket is on, it refuses to remove the last
  one.

### Blocked Principals

To stop a misbehaving token holder without Retiring its Agent, block its Principal. From the next
request on, every token naming it is refused, whichever Issuer signed it, and its Agent's history
stays readable:

```sh
forge-broker block add 2f1c6e0a-8d4b-4c1e-9a7f-3b5d2e8c1a90 --operator
forge-broker block list --operator
forge-broker block remove 2f1c6e0a-8d4b-4c1e-9a7f-3b5d2e8c1a90 --operator
```

- `forge-broker participants child` shows the Principal of `child`, if a token holder registered it.
- `add` refuses what is not a lowercase UUIDv4, but takes a Principal broker has not seen yet.
- Every `trust` and `block` command is served on `broker.sock` only, and never to a token holder.

### Retire an Agent

To free a Name for a fresh Agent, Retire the Agent that holds it:

```sh
forge-broker retire reviewer --operator
```

- It Retires the Agent as `register --replace` does, but leaves the Name free. Calls still awaiting
  a Reply from it go as after a replace: their senders are told it was Retired.
- An Agent bound to an Identity Token is Retired for good: its Principal's tokens are refused on
  every command from then on.
- It refuses a Name that nobody holds, including one whose Agent is already Retired, and a Name
  that a Child being spawned holds or is about to take.
- It is served on `broker.sock` only, and never to a token holder.

## Upgrade

In a clean checkout of `main`:

```sh
git pull --ff-only
cargo build --release --locked -p forge-broker
forgeup install target/release/forge-broker
forgeup pin broker 0.1.0+3333333
forgeup restart broker
```

- The pin replaced becomes the one that `forgeup rollback broker` returns to.
- `forge-broker daemon status` then shows whether the daemon has the commit of this binary.
- Between the pin and the restart, commands run the new build against the old daemon, and fail with
  `version mismatch` if the protocol numbers differ.
- A pending `wait` goes on through a restart. If the new version has another protocol number, the
  wait ends with `version mismatch`, and the agent runs it again.
- A newer daemon moves an older database to its schema at start, forward only, after a checked copy
  in `backups/`. The broker never deletes a backup.
- Copy the skill again if agents have it installed.

## Stop and remove

```sh
forgeup stop broker
forgeup start broker
```

While it is stopped, commands fail after 5 s, and a pending `wait` after 30 s, with exit code 6. Mail
stays. A stopped broker does not start again at login.

To remove it, stop and unpin it, then remove each build that `forgeup list` shows:

```sh
forgeup stop broker
forgeup unpin broker
forgeup list
forgeup remove broker 0.1.0+3333333
```

Then remove what you want of the rest: a `FORGE_BROKER_LOG` line in
`~/.config/environment.d/forge.conf`, the copies of the skill, and the broker's directory, which
holds all mail and its backups. A later `pin` picks that directory up again.

## Standalone

The broker needs no forgeup. Run the daemon in the foreground under a supervisor of your own, such
as a systemd user service you write:

```sh
cargo install --locked --path crates/broker --root ~/.local
forge-broker daemon run --dir ~/.local/share/forge-broker
```

- `daemon run` needs no environment. Without `--dir`, it uses `FORGE_BROKER_DIR` if that is set and
  not empty, else `~/.local/share/forge-broker`. `XDG_DATA_HOME` is ignored. It makes the directory,
  at mode 0700, if it is missing.
- Every other command finds the daemon's socket in that same directory, so set `FORGE_BROKER_DIR`
  for them when the daemon has another `--dir`.
- `FORGE_BROKER_LOG` sets the log level, as above. The log goes to stderr.
- SIGTERM or SIGINT stops it within 30 s, with exit 0.
- Exit 8 means another start cannot help: a migration failed, or the database was refused, as in
  [Restore a backup](#restore-a-backup). Do not restart it then. Any other failure, such as a
  second daemon on the same directory, may pass.
- `FORGE_BROKER_DIR` and `FORGE_BROKER_LOG` are the only Forge variables the daemon reads. Other
  commands also send `FORGE_IDENTITY`. On Spawn the broker also copies `FORGE_HOME` and
  `FORGE_PROFILE` into the Child's environment without interpreting them.

Upgrades and rollbacks are then yours: stop the daemon, put the other binary in place, run
`forge-broker contract restore --dir ~/.local/share/forge-broker` with it when going back, and
start it again.

## Back up

Only a migration makes a backup by itself, named `schema-`, the schema the database had and the time.
To make one by hand, stop the daemon, look for a `broker.sqlite3-journal`, and copy the database:

```sh
forgeup stop broker
cd ~/.local/share/forge/profiles/default/broker
ls
cp broker.sqlite3 backups/by-hand-2026-12-01.sqlite3
forgeup start broker
```

If that journal exists, a transaction was interrupted and the database alone is not whole. Start the
daemon, which undoes that transaction, and begin again. A lost disk loses the backups on it, so copy
them elsewhere too.

## Restore a backup

The daemon refuses to start, and leaves everything untouched, when `broker.sqlite3` is damaged, not a
broker's, has a write-ahead log, is of an unknown or newer schema, or is missing while backups or a
journal of it exist. It then exits with code 8, as after a failed migration, and forgeup does not
start it again. Find out which it was:

```sh
forgeup logs broker --lines 20
```

Restoring is not always the answer:

- A database of a newer schema needs the newer binary: see [Upgrade](#upgrade). To go back instead,
  see [Roll back](#roll-back).
- A failed migration left the database unchanged. The previous build still runs on it, so roll back
  without restoring.

Restoring loses all mail since the backup was made. Put the present database in `set-aside/`, with
its journal if it has one, and copy your backup into its place:

```sh
forgeup stop broker
cd ~/.local/share/forge/profiles/default/broker
ls . backups set-aside
mkdir -p -m 700 set-aside
mv broker.sqlite3 set-aside/by-hand-2026-12-01.sqlite3
mv broker.sqlite3-journal set-aside/by-hand-2026-12-01.sqlite3-journal
cp backups/by-hand-2026-12-01.sqlite3 broker.sqlite3
forgeup start broker
forge-broker daemon status
```

- Try both `mv` commands, even if the database is missing: a journal that stayed could be applied to
  the restored database. Each fails harmlessly if its file does not exist.
- The daemon never reads `set-aside/`, and nothing in it counts as a backup or a journal. Use a name
  there that is not taken.
- A backup of an older schema is migrated at start, after another backup.
- Tell the agents that run. References given out since the backup will come to mean other
  Conversations, and Agents registered since then no longer exist.

To start with an empty database instead, put `broker.sqlite3` and its journal in `set-aside/`, and
everything in `backups/` too, since no new database is made while backups exist.

## Roll back

To go back to the build pinned before the last `pin`:

```sh
forgeup rollback broker
```

It stops the daemon and has the previous build run its `contract restore`. That does nothing
if the database has a schema the previous build can open. If the database is newer, it moves the
database to `set-aside/`, named `schema-`, its schema and the time, and copies the newest backup in
`backups/` that the previous build can open into its place. The backup stays. Without such a backup
it changes nothing and the rollback fails. Then the previous build is pinned and started again.

Rolling back **across a migration** therefore loses all mail since it. The set-aside database keeps
that mail, but only a build of its schema can open it.

To go back further, install and pin the older build, here of commit `1111111`, and restore with it
before it starts:

```sh
git switch --detach 1111111
cargo build --release --locked -p forge-broker
forgeup install target/release/forge-broker
forgeup pin broker 0.1.0+1111111
forgeup stop broker
forge-broker contract restore --dir ~/.local/share/forge/profiles/default/broker
forgeup start broker
```

`contract restore` refuses while the daemon runs, and prints one line: what it found, or which
backup it used and where the database went. `forge-broker contract identity` prints a build's name,
version, commit and Tool Contract as JSON, which forgeup reads on `install`.

If a restore is interrupted after it set the database aside and before the backup was in place,
there is no `broker.sqlite3` while backups exist, so the daemon refuses with exit 8. Finish by hand:
delete any `broker.sqlite3.new`, then copy the backup the restore chose, the newest `schema-` one
the build can open, to `broker.sqlite3`, or move the set-aside database back.

## Accepted limits

- **No proof of identity for host Sessions.** On `broker.sock`, any process of this user can read
  the mail of an Agent not bound to a token, advance its Read Position or reply in its name.
  Unsetting `AI_AGENT` gets around the refusals meant for agents. Keep secrets out of Messages.
- **Spawn can widen permissions and multiply.** If agents may run `forge-broker` without asking, a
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
- Native arguments are stored, shown by `forge-broker agents reviewer` and typed into a shell, so
  they land in its history.
- A Claude flag that the broker does not know, and that takes a value, must be given as
  `--flag=value`. A native argument with a control character, such as a line break, makes the Spawn
  `failed`.
- Spawn takes the state of a shell's terminal for a prompt. A startup file that runs a
  line editor or changes the terminal looks the same; the Spawn is then probably `uncertain`. A shell
  that never shows that state makes it `failed`.
- Linux only. On macOS the broker should compile, but forgeup does not run there and Spawn never
  sees a prompt. On Windows it reports `unsupported`.
