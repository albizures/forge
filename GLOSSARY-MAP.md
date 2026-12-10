# Context Map

## Contexts

- [Skills](./skills/CONTEXT.md) — defines reusable agent workflows
- [Records](./crates/records/CONTEXT.md) — tracks specs, tasks and other Records (`forge-records`)
- [Broker](./crates/broker/CONTEXT.md) — carries Messages between coding agents and Spawns them (`forge-broker`)
- [Workspaces](./crates/workspaces/CONTEXT.md) — registers this machine's Workspace Roots, the Projects in them and their Managed Worktrees (`forge-workspaces`)
- [Forgeup](./crates/forgeup/CONTEXT.md) — the Forge family as a whole: Tools, the Tool Manager and Profiles
- [Crew](./crates/crew/CONTEXT.md) — starts and stops coding agents in a Place on request and issues their Identity Tokens (`forge-crew`)

## Relationships

- **Forgeup and every Tool context**: Forgeup owns the family-wide terms (Tool, Tool Manager, Profile, Tool Contract, Operator, Principal, Identity Token, Issuer); Tool contexts use them and never depend on one another.
- **Records and Forgeup**: Records has no terms of its own for installing or running it. Forgeup's terms cover both.
- **Records and Broker** are independent: neither depends on the other or shares its data. Parent and Child have separate meanings in each context; the Broker's glossary governs `crates/broker/`.
- **Records and Workspaces** share Workspace Id and Project Reference by convention only: neither validates, looks up or copies the other's registry ([ADR-0005](./docs/adr/0005-workspace-ids-and-project-references-match-by-convention.md)). Each glossary defines Workspace, Workspace Id, Project Reference, Project and Slug for its own Tool: the Records glossary governs `crates/records/` and the Workspaces glossary governs `crates/workspaces/`.
- **Broker and Workspaces** are independent: neither depends on the other or shares its data.
- **Crew and Broker** are independent: crew never names broker; the Crew glossary governs `crates/crew/`. Agent differs: a crew Agent is a started process, and becomes a broker Agent only by registering.
- **Crew, Records and Workspaces** are independent; crew shares Workspace Roots with them only through Path Parity, by convention.

## Decision Records

Context-specific decisions belong in each context's `docs/adr/`. Root `docs/adr/` is reserved for decisions that span contexts or govern the repository as a whole.
