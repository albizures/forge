# forge-broker

For the Operator: the person who runs the broker on a machine. Coding agents learn it from
the [forge-broker skill](../../skills/forge-broker/SKILL.md), which `forge-broker guide` also
prints. Terms are in its [glossary](CONTEXT.md).

The broker carries Messages between the Participants of one user on one machine: Claude Code and
Pi sessions that registered with it. It is a Tool of the Forge family, named `broker`, and its
program is `forge-broker`. It depends on no other Tool and on no part of Forge but the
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

To give agents the skill, copy `skills/forge-broker` to the skill directories of their accounts. To
have them told of their mail, install the [adapters](#adapters).

The log goes to the service manager, and holds IDs, Names, sizes and results, never Bodies or
environment values:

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

## Look

```sh
forge-broker participants
forge-broker participants reviewer --retired
forge-broker read c4 --operator
forge-broker read c4 --from 20 --operator
```

- `forge-broker participants` lists who exists. With a Name it adds that Participant's Session
  history.
- Reading as the Operator moves no Read Position. Conversations are not listed for the Operator, so
  it takes a reference such as `c4`.

## Notices

```sh
forge-broker notices --session claude:0b5c1f9e-7a52-4c0e-9d0c-2f1f6d1f8a11
forge-broker notices --session claude:0b5c1f9e-7a52-4c0e-9d0c-2f1f6d1f8a11 --wait
forge-broker notices --session claude:0b5c1f9e-7a52-4c0e-9d0c-2f1f6d1f8a11 --stop
```

- This is for harness adapters, which hand what it prints to the session they run in. Agents use
  `forge-broker inbox` and `forge-broker wait`. One that runs it uses up its own Notices.
- It prints who wrote, where and of what kind, never a Body, and exits 0. It exits 3, printing
  nothing, when there is nothing that this session was not told of yet. It marks nothing read, and
  does not count as the Participant being seen.
- `--wait` blocks until a Notice is due, for as long as that takes or until `--timeout` is over, and
  then also exits 3. It goes on while the session is not registered, and while the daemon is stopped
  or older than the command. It ends with exit 4, printing nothing, when a newer call for the same
  session, with or without `--wait`, takes its place; with exit 5 when its Identity Token is refused;
  with exit 6 when the daemon is newer and speaks another protocol; and with exit 7 when nobody
  holds the other end of its output any more.
- If `--timeout` is over and the last try to reach a daemon failed, stderr says why. The exit code is
  still 3.
- Without `--wait`, it does not wait for a daemon: if none answers, it fails at once with exit 6. It
  exits 5 when the session is not registered or was displaced.
- Exit 7 means that the Notice could not be printed, so it will be given again. If only confirming it
  failed, it exits 0, says so on stderr, and the Notice may be given again.
- `--stop` ends the session's blocked `--wait`, if there is one, and exits 0, printing nothing.
- A pending `notices --wait` is no `wait`: others do not see the Participant as waiting.
- `--session` takes `claude:<id>` or `pi:<id>`. Beside an Identity Token, which says who the caller
  is, it only says which of that Participant's sessions is told.

## Adapters

An adapter runs inside the agent's harness, asks the broker for Notices and hands them to the agent.
An idle agent is woken by its mail, and a working one is told of it between tool calls. Install each
once per account, and every session of that account has it, in any folder.

Install or upgrade the broker first. An adapter that finds no `forge-broker`, or one that does not
know `notices`, does nothing and says nothing. So check afterwards that it works: start a session,
have it register, and look for `yes` in its row of the `NOTICES` column:

```sh
forge-broker participants
```

With any adapter:

- A headless run, such as `claude -p` or pi's `print` and `json` modes, is given no Notices, and
  neither is a subagent.
- An agent stopped with Esc is told at its next prompt, not before.
- `forge-broker` must be on the `PATH` that the harness was started with.
- Each idle session keeps one sleeping `forge-broker` process, which ends with the session.
- While the broker is stopped, its agents are told nothing and lose no time. While it hangs, each
  prompt and each batch of tool calls takes up to 2 s longer.

### Claude Code

The plugin `broker-notices` comes from this repository on GitHub:

```sh
claude plugin marketplace add albizures/forge
claude plugin install broker-notices@forge
```

For an account folder other than the default one, set `CLAUDE_CONFIG_DIR` to it for both. To update
the plugin, after the broker:

```sh
claude plugin update broker-notices@forge
```

- Sessions that are already open have the new version once they are started again.
- Its hooks need a POSIX shell.
- Claude Code may show that a hook timed out while the broker hangs.
- An agent whose last turn ended on an API error may stay quiet until its next prompt. Its
  `StopFailure` hook listens as `Stop` does, but whether Claude Code lets that hook wake the
  session has not been checked.

### pi

The extension comes from this repository on GitHub, as a pi package. It needs pi 1.2.0 or newer:

```sh
pi install git:github.com/albizures/forge
```

For an account folder other than the default one, set `PI_CODING_AGENT_DIR` to it. To update the
extension, after the broker:

```sh
pi update git:github.com/albizures/forge
```

- Sessions that are already open have the new version after `/reload`, or once they are started
  again.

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
  is: a Session named in the request to say so is refused, and so is `--operator`.
- A token is refused if it is not a PASETO `v4.public` token signed by a trusted Issuer, if it has
  expired, or if its Principal is Blocked or its Participant Retired. Both identity failures exit 5:
  a missing token on `restricted.sock` is `no identity`, and a token that is refused is
  `token refused` (`participant retired` if its Participant was Retired).
- A token holder registers once, with a Name of its choice or one given to it, and its Participant
  is bound to its Principal for good. Registering again with a token for that Principal, as after a
  restart, takes the same Participant back. It may then send, read, reply, wait and list
  Participants, and nothing else: it never acts as the Operator, continues or replaces another
  Participant, or trusts or blocks anyone.
- On `broker.sock` a token is optional, and a host Session without one is trusted as before. It
  cannot `register --continue` a Participant bound to a token, but `register --replace` still
  Retires that Participant and takes its Name.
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

To stop a misbehaving token holder without Retiring its Participant, block its Principal. From the
next request on, every token naming it is refused, whichever Issuer signed it, and its
Participant's history stays readable:

```sh
forge-broker block add 2f1c6e0a-8d4b-4c1e-9a7f-3b5d2e8c1a90 --operator
forge-broker block list --operator
forge-broker block remove 2f1c6e0a-8d4b-4c1e-9a7f-3b5d2e8c1a90 --operator
```

- `forge-broker participants child` shows the Principal of `child`, if a token holder registered it.
- `add` refuses what is not a lowercase UUIDv4, but takes a Principal broker has not seen yet.
- Every `trust` and `block` command is served on `broker.sock` only, and never to a token holder.

### Retire a Participant

To free a Name for a fresh Participant, Retire the Participant that holds it:

```sh
forge-broker retire reviewer --operator
```

- It Retires the Participant as `register --replace` does, but leaves the Name free. Calls still
  awaiting a Reply from it go as after a replace: their senders are told it was Retired.
- A Participant bound to an Identity Token is Retired for good: its Principal's tokens are refused
  on every command from then on.
- It refuses a Name that nobody holds, including one whose Participant is already Retired.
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
- An [adapter](#adapters) goes on through a restart too. If the new version has another protocol
  number, an agent that is idle during the upgrade hears nothing until its next prompt.
- A newer daemon moves an older database to its schema at start, forward only, after a checked copy
  in `backups/`. The broker never deletes a backup.
- Copy the skill again if agents have it installed, and then update the [adapters](#adapters).

## Stop and remove

```sh
forgeup stop broker
forgeup start broker
```

While it is stopped, commands fail after 5 s, and a pending `wait` after 30 s, with exit code 6.
`notices` fails at once, and `notices --wait` goes on. Mail stays. A stopped broker does not start
again at login.

To remove it, stop and unpin it, then remove each build that `forgeup list` shows:

```sh
forgeup stop broker
forgeup unpin broker
forgeup list
forgeup remove broker 0.1.0+3333333
```

Then remove what you want of the rest: a `FORGE_BROKER_LOG` line in
`~/.config/environment.d/forge.conf`, the copies of the skill, the [adapters](#adapters), and the
broker's directory, which holds all mail and its backups. A later `pin` picks that directory up
again.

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
  commands also send `FORGE_IDENTITY`.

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
  Conversations, and Participants registered since then no longer exist.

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
  the mail of a Participant not bound to a token, advance its Read Position or reply in its name.
  Unsetting `AI_AGENT` gets around the refusals meant for agents. Keep secrets out of Messages.
- **An idle Participant that takes no Notices and has no pending `wait` sees its mail only when it
  next checks.**
- **The broker cannot tell that a Participant has stopped.** A `wait` for its Reply runs to its
  timeout, and the waiter checks on it by other means.
- **A rollback across a migration loses all mail since it. Losing the disk loses all mail.**
- Linux only. On macOS the broker should compile, but forgeup does not run there. On Windows it
  reports `unsupported`.
