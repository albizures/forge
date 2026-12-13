---
Status: accepted
---

# Forge is a family of independent Tools with an optional Tool Manager

Refined by [ADR-0007](0007-what-tools-may-share.md), which says what Tools may share.

Forge is the name of a family, not of the record system. Each member is a Tool (`forge-<name>`): single-purpose, with its own CLI, daemon, store and migrations, and usable on its own. `forgeup` is the optional Tool Manager: it installs Tools, gives them one layout and one lifecycle CLI, and isolates them in Profiles. Tools never call one another, share data, or link forgeup; forgeup never migrates a Tool's data. This supersedes [ADR-0001](0001-independent-broker-with-its-own-daemon.md) where it says forgeup neither installs nor manages the broker: the broker stays independent of every other Tool, but forgeup now manages it like any Tool.

## Considered Options

- **Every Tool fully self-managed, no forgeup**: rejected. Each Tool would repeat installation, lifecycle commands, environment variables, folders and configuration, and that cost grows with every Tool.
- **Generalize today's forgeup, which owns each Tool's state migration**: rejected. Copy-first staging, receipts and per-revision state would be multiplied across Tools; that machinery is what tangled forgeup.
- **One `forge` dispatcher binary**: rejected. Separate `forgeup` and `forge-<name>` binaries keep each program doing one thing and keep the front door from coupling to every Tool's version.

## Consequences

- Tool versions never need to match; forgeup upgrades one Tool in one Profile at a time.
- Rollback re-pins a Tool's earlier version and restores its pre-migration backup, losing later writes; experiments belong in a cloned Profile.
- Tools are composed only from outside, by the operator or agents.
- Linux is the only supported platform at first; platform-specific parts (service supervision, process identity) sit behind a seam so macOS and Windows can follow.
