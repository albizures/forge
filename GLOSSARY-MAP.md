# Context Map

## Contexts

- [Skills](./skills/CONTEXT.md) — defines reusable agent workflows
- [Forge Runtime](./crates/CONTEXT.md) — provides Forge's cohesive product capabilities
- [Broker](./crates/broker/CONTEXT.md) — carries Messages between coding agents and Spawns them

## Relationships

- **Forge Runtime and Broker** are independent: neither depends on the other or shares its data. Agent, Session, Parent and Child have separate meanings in each context; the Broker's glossary governs `crates/broker/`.

## Decision Records

Context-specific decisions belong in each context's `docs/adr/`. Root `docs/adr/` is reserved for decisions that span contexts or govern the repository as a whole.
