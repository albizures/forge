# ADR-006: Record-update SSE delivery is in-process for V1

- **Status:** Amended — only the single-daemon store ownership lock remains in force
- **Date:** 2026-10-25
- **Decision scope:** Daemon ownership of a store

## Current scope

Amended by [ADR-014](0014-forge-tracks-work-and-never-gates-it-on-judgement.md):
only the exclusive per-store daemon ownership lock remains. Record Update
Subscriptions and SSE delivery were removed with no replacement transport; the lock
was first introduced because their in-process delivery state could not be shared
between daemons.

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
