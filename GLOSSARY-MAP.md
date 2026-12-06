# Context Map

## Contexts

- [Skills](./skills/CONTEXT.md) — defines reusable agent workflows
- [Records](./crates/CONTEXT.md) — tracks specs, tasks and other Records (`forge-records`)
- [Broker](./crates/broker/CONTEXT.md) — carries Messages between coding agents and Spawns them (`forge-broker`)
- [Forgeup](./crates/forgeup/CONTEXT.md) — the Forge family as a whole: Tools, the Tool Manager and Profiles

## Relationships

- **Forgeup and every Tool context**: Forgeup owns the family-wide terms (Tool, Tool Manager, Profile, Tool Contract); Tool contexts use them and never depend on one another.
- **Records and Forgeup**: Records has no terms of its own for installing or running it. The old Revision terms (Forge Revision, Managed Daemon, Management Protocol and the rest) are retired; Forgeup's terms replace them.
- **Records and Broker** are independent: neither depends on the other or shares its data. Parent and Child have separate meanings in each context; the Broker's glossary governs `crates/broker/`.

## Decision Records

Context-specific decisions belong in each context's `docs/adr/`. Root `docs/adr/` is reserved for decisions that span contexts or govern the repository as a whole.
