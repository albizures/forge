---
Status: accepted
---

# Project Ids are matched across Tools by convention only

This supersedes [ADR-0005](0005-workspace-ids-and-project-references-match-by-convention.md), under which a Project was named `<workspace-id>/<slug>` and Tools shared both ids. That tied a Project to one Workspace: the same Project used from a second Workspace, or from a machine whose Workspaces are named differently, became another Project.

A Project is now a Project Id, such as `forge`: chosen by the user, never changed, and belonging to no Workspace. It is the same in every Tool and on every machine by convention only. Each Tool registers Projects on its own and is complete alone; none is the main registry, and no Tool validates an id against another, looks it up there or copies it. This follows the rules of [ADR-0007](0007-what-tools-may-share.md).

Only forge-workspaces links folders to Projects. Every other Tool takes the Project Id from its caller, who can ask forge-workspaces for it and pass it on. A Workspace Id is machine-local: it names a folder on one machine, and no Tool but forge-workspaces reads it.

Drift concerns a pair of Tools the user uses together, never one Tool, and is found from outside by comparing their registries.

## Considered Options

Carried over from ADR-0005:

- **A `forge-projects` Tool that the others ask**: rejected. Every command that names a Project would depend on another daemon being up and of a compatible version, and the Tools would no longer stand alone.
- **A shared projects file that Tools migrate**: rejected. Several Tools would migrate, lock and interpret one file, and a Profile rollback of one Tool would change what the others see.

Rejected since:

- **A Remote URL as the identity**: it breaks on forks, on renamed or several remotes, and on Projects that have none.
- **Generated ids with a name**: every Project would have two identifiers, and typing the name would need a lookup.
- **A committed marker in each repo**: it changes every repo before Forge can be used there, and finds nothing at a Workspace Root, where agent sessions start.
- **Accepting any valid id on first use**: a mistyped id would silently misfile work. In Records it would be permanent, since a Project Scope never changes.
- **forge-workspaces as the reference every Tool must match**: using one Tool alone, or a Project with no repository, would look like a fault.

## Consequences

- A Project used in several Tools is registered several times.
- Without forge-workspaces nothing maps a folder to a Project, so the caller must know the id.
- A Project registered in one Tool and missing from another, or registered there under another id, is not detected by either.
- Two different Projects given the same id are one Project to every Tool. The user keeps ids distinct.
- A Project Id can't be renamed, since nothing could follow the rename across Tools.
