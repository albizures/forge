# Workspaces are ids and Projects have no folders

- **Status:** Accepted, superseded in part
- **Date:** 2026-12-07
- **Partially superseded by:** [ADR-017](0017-one-board-per-profile.md) for the Workspace, the Workspace Marker and the Checkout guard. "Projects have no folders" and "Records resolves no Project from the cwd" still stand; a Project is now named by a Project Id ([root ADR-0008](../../../../docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md)).

The old `forge` gave every Workspace a fixed filesystem root and every Project a registered folder inside it. The daemon resolved the caller's cwd against those paths, read git to check a Project's `origin`, and created Managed Worktrees for Tasks. Those facts only make sense on one machine, while a record system should work from any machine, and the worktree side now belongs to forge-workspaces, which shares only Workspace Ids and Project References with Records, by convention ([root ADR-0005](../../../../docs/adr/0005-workspace-ids-and-project-references-match-by-convention.md)). Records therefore drops Workspace roots and Project folders: a Workspace is only a Workspace Id, a Project is a Slug with an optional Remote URL that Records never checks, and the daemon never sees a cwd, reads git or touches the filesystem outside its own directory. Three decisions follow.

**The Workspace is resolved on the client through the Workspace Marker.** `workspace link` writes a `.forge-records` file holding only the Workspace Id. The CLI walks up from the canonical cwd to the nearest marker and sends the id; `--workspace`, or the Workspace of a qualified Project Reference, wins over it. Because the marker holds no path it may be committed and serves every machine.

**Records resolves no Project from the cwd.** A Project is always what the caller typed: a Project Reference, or a bare Slug in the selected Workspace.

**A Checkout is opaque `(Machine, Path)` data guarded on the client by the Workspace Marker.** The CLI canonicalises the path, requires an existing directory, and refuses it unless the nearest marker above it names the Task's Workspace. The daemon stores the pair and reports it, but never creates, checks or removes the folder.

## Considered Options

For resolving the Workspace:

- **Daemon-side matching of stored roots**: rejected. It is what the old `forge` did: the daemon keeps one machine's paths and every request carries a cwd.
- **A `root → id` mapping in the Profile directory**: rejected. It is still machine-local state, kept apart from the folders it describes, so it goes stale when a folder moves and can't be shared through the repository.

For the Project:

- **Match the Checkout, then the repository's `origin`, against registered Projects**: rejected. It brings git and machine-local paths back into Records and guesses when two Projects share a remote.
- **Keep Project folders**: rejected. They are the machine-local facts this decision removes, and forge-workspaces already records where each Project's repository is.

For the Checkout:

- **A bare path**: rejected. A path means nothing without the computer it is on, so the data could not later span several machines.
- **Records checks or creates the folder**: rejected. The daemon would touch the filesystem and could only check its own machine; creating folders is forge-workspaces' job.

## Consequences

- The same Workspace Id and markers work on every machine, but each machine needs its markers linked or committed before commands select a Workspace without `--workspace`.
- Commands outside every linked folder fail with `workspace-selection-required` unless the caller names a Workspace.
- Records can't tell whether a Remote URL or a Checkout is still true. Comparing them with forge-workspaces or git is left to a separate check outside Records.
- A Checkout can't point into a folder linked to another Workspace, but it can outlive its folder until someone clears it.
