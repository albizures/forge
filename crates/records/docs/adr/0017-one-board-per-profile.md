# One board per Profile

- **Status:** Accepted
- **Date:** 2026-12-13
- **Supersedes in part:** [ADR-016](0016-workspaces-are-ids-and-projects-have-no-folders.md): the Workspace, the Workspace Marker and the Checkout guard. "Projects have no folders" and "Records resolves no Project from the cwd" still stand.

Records split its board by Workspace and refused Relationships and Project Scopes across the split. That partition was an integrity rule, not access control: any caller could name any Workspace. It protected nothing, yet it cost every command a Workspace to choose, through a marker file or a flag, even though a Record Identifier is already unique. A Project also no longer belongs to a Workspace ([root ADR-0008](../../../../docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md)), so nothing is left for a Workspace to group.

Records therefore has no Workspaces. One Profile's store is one board: a Record carries only its Project Scope, any two Records may be related whatever their Projects, and a Record is found by its id from any folder. Whoever wants separate boards uses separate Profiles.

The Workspace Marker goes with the Workspace, and the Checkout guard goes with the marker. Setting a Checkout still requires an existing directory and stores its canonical path and Machine, but no longer asks what the folder belongs to. Leftover `.forge-records` files are ignored.

## Considered Options

- **Keep the partition, with Projects shared between Workspaces**: rejected. Every command would still have to select a Workspace, and links across the split would still be refused.
- **Keep Workspace as an optional label**: rejected. Nothing needs it now, and it can be added later without a break.
- **Make the marker a folder's default Project**: rejected. That is a Project marker in each repo, which root ADR-0008 rejects, and Records would resolve a Project from the cwd.

## Consequences

- Unrelated work in one Profile shares a board.
- Projectless Records have no Project to filter by; they can only be listed together.
- A Checkout can point at an unrelated folder.
