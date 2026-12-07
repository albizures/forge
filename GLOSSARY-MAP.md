# Context Map

## Contexts

- [Skills](./skills/CONTEXT.md) — defines reusable agent workflows
- [Records](./crates/CONTEXT.md) — tracks specs, tasks and other Records (`forge-records`)
- [Broker](./crates/broker/CONTEXT.md) — carries Messages between coding agents and Spawns them (`forge-broker`)
- [Workspaces](./crates/workspaces/CONTEXT.md) — registers this machine's Workspace Roots, the Projects in them and their Managed Worktrees (`forge-workspaces`)
- [Forgeup](./crates/forgeup/CONTEXT.md) — the Forge family as a whole: Tools, the Tool Manager and Profiles

## Relationships

- **Forgeup and every Tool context**: Forgeup owns the family-wide terms (Tool, Tool Manager, Profile, Tool Contract); Tool contexts use them and never depend on one another.
- **Records and Forgeup**: Records has no terms of its own for installing or running it. The old Revision terms (Forge Revision, Managed Daemon, Management Protocol and the rest) are retired; Forgeup's terms replace them.
- **Records and Broker** are independent: neither depends on the other or shares its data. Parent and Child have separate meanings in each context; the Broker's glossary governs `crates/broker/`.
- **Records and Workspaces** share Workspace Id and Project Reference by convention only: neither validates, looks up or copies the other's registry ([ADR-0005](./docs/adr/0005-workspace-ids-and-project-references-match-by-convention.md)). Project, Repository, Managed Worktree, Worktree Root, Worktree Safety Assessment and Slug (and Forge Workspace, Project Setup Hook and Task Branch for Workspace, Setup Hook and Worktree Branch) are also defined, for the old `forge`, in the Records glossary until the cutover; the Workspaces glossary governs `crates/workspaces/`.
- **Broker and Workspaces** are independent: neither depends on the other or shares its data.

## Decision Records

Context-specific decisions belong in each context's `docs/adr/`. Root `docs/adr/` is reserved for decisions that span contexts or govern the repository as a whole.
