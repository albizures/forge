---
Status: superseded by ADR-0008
---

# Workspace Ids and Project References are matched across Tools by convention only

Superseded by [ADR-0008](0008-project-ids-are-matched-across-tools-by-convention.md): Tools share only Project Ids, and a Project belongs to no Workspace. The body below is historical.

forge-records and forge-workspaces both name Workspaces by Workspace Id and Projects by Project Reference (`<workspace-id>/<slug>`), and agents pass the same strings to both. Neither Tool validates them against the other, looks the other's registry up, or keeps a copy of it: each registers its own Workspaces and Projects, and the strings mean the same thing only because the Operator registers them alike. This keeps [ADR-0002](0002-forge-is-a-family-of-independent-tools.md)'s rule that Tools never call one another or share data, and lets each Tool run, upgrade and roll back without the other.

## Considered Options

- **A third `forge-projects` Tool that both ask**: rejected. Every command in either Tool would depend on a third daemon being up and of a compatible version, and the Tools would no longer stand alone.
- **A shared projects file that both read**: rejected. It is shared data under another name: two Tools would migrate, lock and interpret one file, and a Profile rollback of one Tool would change what the other sees.

## Consequences

- A Workspace or Project registered in one Tool and not the other, or under another id, is not detected by either. Drift is found out of band, by comparing the two registries from outside.
- Records keeps no machine-local paths and Workspaces keeps no Remote URL; whoever needs both reads each from its own Tool, or `origin` live from git.
- Renaming a Workspace Id or Slug is impossible in both Tools, since nothing could follow the rename across them.
