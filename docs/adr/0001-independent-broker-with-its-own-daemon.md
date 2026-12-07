---
Status: partially superseded by ADR-0002 (forgeup now manages the broker as a Tool)
---

# Independent broker with its own daemon, outside forgeup

Agents need to exchange messages and start one another, whether or not their work is tracked in Forge. The broker is a separate context in this workspace: crate and binary `broker`, with its own daemon and database. It depends on no Forge crate, no Forge crate depends on it, and forgeup neither installs nor manages it.

This clarifies the scope of Forge Runtime's [ADR-0001](../../crates/records/docs/adr/0001-daemon-first-interfaces.md): its single central daemon is the one authority for Forge's Records and interfaces, not for every program in this repository. The broker does not share that daemon or its RPC contract.

## Considered Options

- **Host the broker in `forge-server`**: rejected. Forge's port changes per revision, two revisions' daemons can run at once, rollback and upgrades would contend for the broker's database, and pending waits would block daemon stop.
- **Manage a separate broker daemon with forgeup**: rejected. It would tie the broker's lifetime and state to the Active Forge Revision, and forgeup registers exactly one CLI and one daemon.

## Consequences

- Forge and the broker can be installed, upgraded, stopped and rolled back separately; neither's outage stops the other.
- The broker needs its own installation, client contract, migrations and process management.
- The contexts share no identifiers or data. Messages have no dedicated field for a Forge Record.
