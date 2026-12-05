# Tool Contract

For Tool authors. This is the normative text of **Tool Contract 1**: every rule the Tool Manager,
`forgeup`, relies on to install, identify, start, stop, check and roll back a Tool without knowing
which Tool it is. A Tool that follows it needs nothing else from forgeup, and you should not need to
read forgeup's code. Terms are in the [Forgeup context](../crates/forgeup/CONTEXT.md).

The `forge-tool-contract` crate implements this document. It holds the contract's values and types,
a blocking client and a conformance helper. Every Tool and forgeup depend on it, and it depends on
no Tool and not on forgeup. Where the crate and this document disagree, one of them has a bug, and
both are fixed in the same change.

The contract has five parts: identity, `daemon run`, the status query, exit codes and stop, and
restore. A Tool implements all five, including a Tool with no store.

## Tool Name

A Tool is known by its Tool Name, such as `broker`.

- A Tool Name matches `[a-z][a-z0-9]*` and is at most 16 bytes. It has no uppercase letters, no
  leading digit and no `-`.
- The Tool's program is named `forge-<name>`. forgeup refuses a binary whose file name and identity
  disagree.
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
- The Tool creates `<dir>` at mode 0700 if it is missing, and writes only inside it.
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
- If the store is newer and no openable backup exists, restore changes nothing and exits nonzero.
- A missing or empty `<dir>` is a no-op that exits 0.
- A Tool with no store does nothing and exits 0.

Also:

- The set-aside store is never deleted. Later writes leave the live store but stay recoverable by
  hand.
- The set-aside store must not trip the Tool's own "missing store with backups present" refusal.
- Restore takes the same exclusive lock as `daemon run`, so it fails as an ordinary error while the
  daemon runs.
- It prints one human line on stdout, which forgeup passes on to the user.
- It never exits 8.

## Versioning

- The contract version is one integer. Tool Contract 1 is the first; Management Protocol revisions
  are not continued.
- Each Tool build implements exactly one version, and states it in `contract`. A consumer supports a
  set of versions and refuses a Tool outside it.
- Any breaking change to any of the five parts bumps the integer. Adding an optional field does not.
- The identity keys `name` and `contract`, the path `/contract/status` and the `identity` wrapper in
  the status answer never change, in any version. A consumer can always read them and refuse an
  unsupported version cleanly.
- A breaking change in the `forge-tool-contract` crate is a contract version bump, because the crate
  is the contract.

## Standalone default directory

This section is a convention, not a versioned part of the contract.

Run by hand, without `--dir`, a Tool may default its directory to:

1. `FORGE_<NAME>_DIR`, with the Tool Name uppercased (`FORGE_BROKER_DIR` for `broker`), if set and
   not empty
2. else `$HOME/.local/share/forge-<name>`. `XDG_DATA_HOME` is ignored, and an empty `HOME` counts
   as unset.

`FORGE_<NAME>_DIR` is the only Forge variable a Tool reads. It never reads `FORGE_HOME` or
`FORGE_PROFILE` and never works out a Profile's path: forgeup's Tool Shim does that and sets
`FORGE_<NAME>_DIR`. Profiles and the Forge Home layout belong to forgeup and are not part of the
contract.

## Proving conformance

The crate's conformance helper runs your binary through every rule above. Enable the crate's
`conformance` feature in your dev-dependencies and add one test that calls the helper with the path
of your built binary (for an integration test, `env!("CARGO_BIN_EXE_forge-<name>")`). The helper
makes its own temporary directories and stops any daemon it started.

The helper needs to know about your store. Give it exactly one of:

- a `Scenarios` implementation, if your Tool has a store. Each method prepares a directory it is
  given:
  - `newer_store`: a store newer than this build can open
  - `newer_store_with_backup`: the same, plus a backup this build can open
  - `failing_migration` (optional): a store whose migration fails
- a no-store declaration, if your Tool has none

On any binary, it checks that:

- `contract identity` prints valid JSON, its `name` matches the binary's `forge-<name>` file name,
  its `contract` is the crate's version, and its output is the same on every run
- `daemon run` creates the directory at 0700 and `<name>.sock` at 0600
- the status answer's `identity` equals the identity output, and `started` lies between just before
  the start and now
- a second `daemon run` on the same directory fails with a code other than 0 or 8
- a stale socket file is replaced
- an over-long directory fails before bind with a code other than 8
- SIGTERM gives exit 0 within 30 s, removes the socket and releases the lock, so a restart succeeds
- `contract restore` on a missing or empty directory exits 0 and changes nothing, and fails while
  the daemon runs

With `Scenarios`, it also checks that:

- `daemon run` exits 8 on a newer store, and on a failing migration if you supplied one, and never
  creates a socket
- `contract restore` on a newer store with a backup exits 0, and the next `daemon run` answers the
  status query
- `contract restore` on a newer store with no backup exits nonzero and leaves the directory
  byte-identical

With the no-store declaration, it checks that `contract restore` is always a no-op that exits 0,
and skips the exit-8 checks.

A failed check names the rule it broke and its evidence: the exit code, the tail of stderr, or the
file mode it found.
