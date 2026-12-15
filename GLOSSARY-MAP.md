# Context Map

## Contexts

- [Skills](./skills/CONTEXT.md) — defines reusable agent workflows
- [Records](./crates/records/CONTEXT.md) — tracks specs, tasks and other Records (`forge-records`)
- [Broker](./crates/broker/CONTEXT.md) — carries Messages between registered Participants (`forge-broker`)
- [Workspaces](./crates/workspaces/CONTEXT.md) — registers this machine's Workspace Roots, the Projects linked in them, their Managed Worktrees, and the Root Links each root holds to its Source Repository (`forge-workspaces`)
- [Memory](./crates/memory/CONTEXT.md) — keeps provisional facts that agents learn, until they reach the docs (`forge-memory`)
- [Forgeup](./crates/forgeup/CONTEXT.md) — the Forge family as a whole: Tools, the Tool Manager and Profiles
- [Crew](./crates/crew/CONTEXT.md) — starts and stops coding agents in a Place on request and issues their Identity Tokens (`forge-crew`)

## Relationships

- **Forgeup and every Tool context**: Forgeup owns the family-wide terms (Tool, Tool Manager, Profile, Tool Contract, Operator, Principal, Identity Token, Issuer); Tool contexts use them and never depend on one another.
- **Records and Forgeup**: Records has no terms of its own for installing or running it. Forgeup's terms cover both.
- **Records and Broker** are independent: neither depends on the other or shares its data.
- **Records, Workspaces and Memory** share only the Project Id, by convention: none validates, looks up or copies another's registry ([ADR-0008](./docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md)). Each glossary defines Project for its own Tool. Workspace is a term of Workspaces alone.
- **Broker and Workspaces** are independent: neither depends on the other or shares its data.
- **Crew and Broker** are independent: crew never names broker; the Crew glossary governs `crates/crew/`.
- **Crew, Records and Workspaces** are independent; crew shares Workspace Roots with Workspaces only, through Path Parity, by convention.

## Decision Records

Context-specific decisions belong in each context's `docs/adr/`. Root `docs/adr/` is reserved for decisions that span contexts or govern the repository as a whole.
