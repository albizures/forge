# Tool Contract

For Tool authors. This is the normative text of **Tool Contract 1**: every rule the Tool Manager,
`forgeup`, relies on to install, identify, start, stop, check and roll back a Tool without knowing
which Tool it is. A Tool that follows it needs nothing else from forgeup, and you should not need to
read forgeup's code. Terms are in the [Forgeup context](../crates/forgeup/CONTEXT.md).

The `forge-tool-contract` crate implements this document. It holds the contract's values and types,
a blocking client and a conformance helper. Every Tool and forgeup depend on it, and it depends on
no Tool and not on forgeup. Where the crate and this document disagree, one of them has a bug, and
both are fixed in the same change. Why the crate exists:
[ADR 0004](adr/0004-tools-share-one-contract-crate.md).

The contract has five parts: identity, `daemon run`, the status query, exit codes and stop, and
restore. A Tool implements all five, including a Tool with no store.

## Tool Name

A Tool is known by its Tool Name, such as `broker`.

- A Tool Name matches `[a-z][a-z0-9]*` and is at most 16 bytes. It has no uppercase letters, no
  leading digit and no `-`.
- The Tool's program is named `forge-<name>`.
- Every contract command is a subcommand of `contract`, except `daemon run`.

## Identity

```sh
forge-<name> contract identity
```

It prints one JSON object on stdout and exits 0:

```json
{"name": "broker", "version": "0.4.0", "commit": "<full git hash>", "dirty": false, "contract": 1}
```

| Field      | Type    | Meaning                                                          |
| ---------- | ------- | ---------------------------------------------------------------- |
| `name`     | string  | The Tool Name.                                                   |
| `version`  | string  | The Tool's own version.                                          |
| `commit`   | string  | The full git hash the build was made from. Required.             |
| `dirty`    | boolean | Whether the build's checkout had uncommitted changes.            |
| `contract` | integer | The Tool Contract version this build implements: `1`.            |

- It never reads config or the environment, never touches a directory or socket, and never needs a
  running daemon. forgeup runs it on a binary before installing it.
- Its output is identical on every run of the same binary.
- Consumers ignore unknown fields, so a Tool may add fields of its own.

## `daemon run`

```sh
forge-<name> daemon run --dir <dir>
```

The directory holds everything the Tool keeps.

- Supervisors, forgeup included, always pass an absolute `--dir`.
- The Tool creates `<dir>` at mode 0700 if it is missing, and keeps its own state only inside it.
  It writes outside `<dir>` only when a command asks it to change something there, such as a
  folder the Operator registered with it.
- It needs no environment variables.
- It holds an exclusive lock inside `<dir>` for its whole run. A second `daemon run`, or a
  `contract restore`, on the same directory fails as an ordinary error.
- It opens its store and migrates it before anything else. Only then does it bind its socket, so a
  failed migration never produces a socket.

Config and logs are conventions, not contract: a Tool with config reads `config.toml` in `<dir>`, and
a Tool logs to stderr.

### The socket

- The socket is `<dir>/<name>.sock`, at mode 0600.
- A stale socket file, left by a crash, is replaced at start.
- A socket path longer than 107 bytes (the 108-byte `sun_path` limit) is an ordinary failure before
  bind. The path is never truncated.
- The socket speaks HTTP/1.1. A Tool may serve its own requests on it beside the status query.

## Status query

```http
GET /contract/status HTTP/1.1
```

Sent on `<dir>/<name>.sock`.

- The request needs no headers beyond the `Host` that HTTP/1.1 requires (the crate's client sends
  `Host: localhost`). No Tool may put a protocol gate or authentication on this path. Other methods
  on the path are unspecified.
- The answer is `200` with `content-type: application/json` and this body:

  ```json
  {"identity": <exactly what contract identity prints>, "started": <ms since the Unix epoch>}
  ```

  `started` is when this run of the daemon started, so a consumer can tell a restarted daemon from
  the one before it. Consumers ignore unknown fields.
- Since the socket is bound only once the store is ready, any answer means the Tool is ready. The
  answer has no readiness field.
- The Tool builds the answer once at start, and never waits on its store or on in-flight work to
  send it. The contract sets no time limit; consumers choose their own timeouts.

A consumer counts anything else as "not answering":

- no socket, or a refused connection
- a status code other than 200
- a body that won't parse
- no answer within the consumer's timeout

## Exit codes and stop

`daemon run` exits with:

| Code          | Meaning                                                                  |
| ------------- | ------------------------------------------------------------------------ |
| 0             | A clean stop after SIGTERM or SIGINT.                                    |
| 8             | Needs an operator: restarting cannot help.                               |
| any other     | An ordinary failure. A supervisor may restart the Tool.                  |

Exit 8 covers exactly two cases: a failed migration, and a refused store (newer, foreign or
damaged). Use it for nothing else, or a supervisor gives up on a failure a restart would fix. A
second daemon on the same directory, or a socket path that is too long, is an ordinary failure.

Only `daemon run` reserves 8. Other commands keep their own exit codes.

On SIGTERM, and on SIGINT for foreground use, the Tool:

1. stops accepting connections
2. finishes or aborts in-flight work
3. removes its socket
4. releases its lock
5. exits 0, within 30 s of the signal

There is no stop request over the socket. A supervisor may send SIGKILL after 30 s. SIGKILL at any
moment must never corrupt the store, and the next start recovers.

## Restore

```sh
forge-<name> contract restore --dir <dir>
```

forgeup runs it during a Rollback, with the build being rolled back to, before it re-pins that
build. Only that build knows which stores it can open. The contract states what restore does, not
how: the backup format and location are the Tool's own business.

- If the store in `<dir>` is one this build can open, or older (the next start migrates it
  forward), restore does nothing and exits 0.
- If the store is newer and a backup this build can open exists, restore sets the current store
  aside inside `<dir>`, puts the newest openable backup in its place, and exits 0.
- If the store is newer and no openable backup exists, restore changes nothing, leaving `<dir>`
  byte-identical, and exits nonzero.
- A missing `<dir>` is a no-op that exits 0, and `<dir>` stays missing: check for it before taking
  the lock, which would create it.
- An empty `<dir>` is a no-op that exits 0.
- For a Tool with no store, every restore is a no-op that exits 0.

A no-op restore removes or renames no entry in `<dir>`, and the next `daemon run` on `<dir>`
starts as it would have before. It may take its lock, creating the lock file, and the store's
engine may touch its own files (SQLite's `-wal` and `-shm`), so a no-op may create files and change
their contents.

Also:

- The set-aside store is never deleted. Later writes leave the live store but stay recoverable by
  hand.
- The set-aside store must not trip the Tool's own "missing store with backups present" refusal.
- Restore takes the same exclusive lock as `daemon run`, so it fails as an ordinary error while the
  daemon runs.
- It prints one human line on stdout, which forgeup passes on to the user.
- It never exits 8.

## Versioning

- The contract version is one integer. Tool Contract 1 is the first.
- Each Tool build implements exactly one version, and states it in `contract`. A consumer supports a
  set of versions and refuses a Tool outside it.
- Any breaking change to any of the five parts bumps the integer. Adding an optional field does not.
- The identity keys `name` and `contract`, the path `/contract/status` and the `identity` wrapper in
  the status answer never change, in any version. A consumer can always read them and refuse an
  unsupported version cleanly.
- A consumer reads `name` and `contract` first, and refuses a `contract` it does not support before
  it reads any other field, since another version may have changed them. The crate's client does
  this for `contract identity` and for the status answer's `identity`: it reports an unsupported
  version as such, with the version it found, never as output that won't parse.
- A breaking change in the `forge-tool-contract` crate is a contract version bump, because the crate
  is the contract.

## Standalone default directory

This section is a convention, not a versioned part of the contract.

Run by hand, without `--dir`, a Tool may default its directory to:

1. `FORGE_<NAME>_DIR`, with the Tool Name uppercased (`FORGE_BROKER_DIR` for `broker`), if set and
   not empty
2. else `$HOME/.local/share/forge-<name>`. `XDG_DATA_HOME` is ignored, and an empty `HOME` counts
   as unset.

A Tool reads exactly two Forge variables of its own: `FORGE_<NAME>_DIR` and `FORGE_<NAME>_LOG`. The
second only sets the log level of the Tool's daemon, as `off`, `error`, `warn`, `info` (the
default), `debug` or `trace`, and a value that is none of them is a `usage` failure. A Tool never looks at `FORGE_HOME` or
`FORGE_PROFILE` to find its data or a Profile, and never works out a Profile's path: forgeup's Tool
Shim does that and sets `FORGE_<NAME>_DIR`. Profiles and the Forge Home layout belong to forgeup and
are not part of the contract. Besides its own two, a Tool may read the Identity Token in
`FORGE_IDENTITY` to identify its caller ([ADR-0006](adr/0006-one-identity-token-for-every-tool.md)),
and never logs it.

A Tool may copy `FORGE_HOME` and `FORGE_PROFILE` unchanged, and its own `FORGE_<NAME>_DIR` made
absolute, into the environment of a process started at its request, so that the process reaches the
same Profile. A Tool that starts agents, such as forge-crew, does this. The Tool does nothing else
with those values.

## Proving conformance

The crate's conformance helper runs your binary through every rule above. Enable the crate's
`conformance` feature in your dev-dependencies and add one test that calls the helper with the path
of your built binary and says whether your Tool has a store. The type system makes you pick one:
`Store::With` your store's `Scenarios`, or `Store::Without`.

A Tool with no store declares it:

```rust
use forge_tool_contract::conformance::{Conformance, Store};

#[test]
fn follows_the_tool_contract() {
    Conformance::new(env!("CARGO_BIN_EXE_forge-<name>"), Store::Without)
        .run()
        .expect("forge-<name> follows the Tool Contract");
}
```

A Tool with a store implements `Scenarios`, whose methods each prepare a directory the helper gives
them (existing, empty, mode 0700) and panic if they cannot:

- `newer_store`: a store from a later build, with no backup this build can open
- `newer_store_with_backup`: a store from a later build, with at least one backup this build can
  open
- `failing_migration` (optional): a store whose migration fails. It returns `true` once it has set
  one up. The default leaves the directory alone and returns `false`, and the helper skips that
  check.

```rust
use std::path::Path;

use forge_tool_contract::conformance::{Conformance, Scenarios, Store};

struct MyStore;

impl Scenarios for MyStore {
    fn newer_store(&self, dir: &Path) { /* write a newer store into dir */ }
    fn newer_store_with_backup(&self, dir: &Path) { /* the same, plus an openable backup */ }
}

#[test]
fn follows_the_tool_contract() {
    Conformance::new(env!("CARGO_BIN_EXE_forge-<name>"), Store::With(&MyStore))
        .run()
        .expect("forge-<name> follows the Tool Contract");
}
```

`run` makes its own temporary directories under the system's (`TMPDIR`), which must leave room for
a socket path, and stops every daemon it started, whether a check passed or not. It stops at the
first rule broken.

On any binary, it checks that:

- `contract identity` exits 0 and prints valid JSON, its `name` is a Tool Name that matches the
  binary's `forge-<name>` file name, its `contract` is the crate's version, and its output is the
  same on every run
- `contract restore` on a missing directory exits 0 and leaves it missing
- `daemon run` on a missing directory answers the status query, and creates the directory at 0700
  and `<name>.sock` at 0600
- the status answer's `identity` equals the identity output, and `started` lies between just before
  the start and the answer
- a second `daemon run` on the same directory fails with a code other than 0 or 8
- `contract restore` fails while the daemon runs
- SIGTERM gives exit 0 within 30 s and removes the socket, every time the helper stops a daemon
- SIGTERM releases the lock, so a restart succeeds
- a stale socket file is replaced
- a directory whose socket path is 108 bytes fails with a code other than 0 or 8, and binds nothing
  at the path cut to 107 bytes
- `contract restore` on an empty directory, and on the directory of a daemon that ran and stopped,
  exits 0 and removes or renames no entry that was there, and the next `daemon run` on that
  directory answers the status query and stops cleanly. Created files and changed contents are
  allowed.

With `Store::With`, it also checks, each scenario in a fresh directory, that:

- `daemon run` on `newer_store` exits 8 without answering the status query, and leaves no socket
- `contract restore` on that same directory, after `daemon run` refused it, exits nonzero (not 8)
  and leaves the directory byte-identical: every file name and every file's contents, in the whole
  tree, are as before
- `daemon run` on `failing_migration`, if supplied, exits 8 without answering, and leaves no socket
- `contract restore` on `newer_store_with_backup` exits 0, and the next `daemon run` answers the
  status query and stops cleanly on SIGTERM

With `Store::Without`, it skips these checks: `contract restore` must be a no-op on an empty
directory and on one where the daemon has run and stopped, which the checks above cover.

A failed check returns a `Failure`: its `rule` names the rule broken, and its `evidence` holds what
the helper found, such as the exit code and the tail of stderr, the file mode, or the paths a
command added, removed or changed. Its text, which
`expect` prints, gives both.
