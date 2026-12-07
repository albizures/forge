# ADR-006: Record-update SSE delivery is in-process for V1

- **Status:** Amended — only the single-daemon store ownership lock remains in force, now as the Tool Contract's directory lock
- **Amended by:** [ADR-014](0014-forge-tracks-work-and-never-gates-it-on-judgement.md), [ADR-015](0015-one-local-daemon-over-an-owner-only-unix-socket.md)
- **Date:** 2026-10-25
- **Decision scope:** Daemon ownership of a store

## Current scope

Amended by [ADR-014](0014-forge-tracks-work-and-never-gates-it-on-judgement.md):
only the exclusive per-store daemon ownership lock remains. Record Update
Subscriptions and SSE delivery were removed with no replacement transport; the lock
was first introduced because their in-process delivery state could not be shared
between daemons.

Amended by [ADR-015](0015-one-local-daemon-over-an-owner-only-unix-socket.md): the
ownership lock is now the Tool Contract's directory lock. `forge-records daemon run`
takes an exclusive lock on `records.lock` in its directory before it opens or
migrates `records.sqlite3`, and holds it until it stops; `contract restore` takes
the same lock. A second daemon or a restore on the same directory fails as an
ordinary error. The sidecar lock beside a configured store path, and the HTTP
listener the Decision below mentions, are gone. The rest of the Decision
holds: the lock establishes ownership only, and direct SQLite
access remains possible.

## Decision

V1 permits one Forge daemon per SQLite store. Before binding its HTTP listener,
the daemon acquires and retains a non-blocking exclusive advisory lock on a
sidecar file beside the configured store. A competing daemon fails startup
clearly. Closing the owning daemon releases the advisory lock so a later daemon
can start.

The lock establishes daemon ownership only. It is not a SQLite writer lock and
does not prohibit intentional direct SQLite access.

## Consequences

- A second daemon cannot appear healthy on another listener while sharing an
  active store.
- Operators must use a distinct store for each concurrently running daemon.
- Direct SQLite writers remain possible; the lock does not stop them.

## Replacement condition

Replace this decision before supporting multiple daemons for one store.

## References

- Subscription removal
- Spec #510, “Make record-update SSE delivery lifecycle-safe”
