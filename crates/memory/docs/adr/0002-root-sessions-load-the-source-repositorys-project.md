# Root sessions load the Source Repository's Project

A session that starts at a Workspace Root, outside every Repository, loads the Memories that apply everywhere and those of the Project of the Workspace's Source Repository, the Repository that holds the files the Workspace's sessions share. It never loads every Project of the Workspace. The Index ends with a line naming the Workspace's other Projects and `forge-memory index --project <id>`, and the forge-memory skill tells agents to load a Project's Memories once they know their task involves it, and before their first change, build or command in it. Facts about the Workspace's own setup are recorded under the Source Repository's Project.

## Context

The session-start script used to load every Project of the Workspace in a root session, so that the agent had everything up front whatever its task. As Projects were added, that Index filled with Memories unrelated to the task, and once it reached its cap of 9,000 characters the Memories written or confirmed longest ago were left out, relevant or not. Facts about the Workspace's own setup, such as its Root Links, shared skills, root agent instructions and hooks, had no Project that obviously owned them, so agents recorded them as applying everywhere, and they then loaded in unrelated Workspaces.

forge-memory doesn't look at folders, so the choice is made by the skill's script from `forge-workspaces here`, which names the Source Repository ([ADR-0007](../../../../docs/adr/0007-what-tools-may-share.md)).

## Considered Options

- **Load every Project, as before**: rejected, for the cap and the noise above.
- **Load only what applies everywhere**: rejected. Setup facts would still have nowhere to go but everywhere.
- **Load the Source Repository's Project in every session, inside Repositories too**: deferred. `here` names it in every answer, so a later change can.
- **A Workspace scope in forge-memory**: rejected. forge-memory knows Projects only; Workspace stays a term of forge-workspaces.

## Decision

At a Workspace Root:

- with a Source Repository, the Index is for its Project only;
- with none (`source_repository` is `null`), only what applies everywhere, without a notice;
- with a forge-workspaces too old to name it (the field is missing), only what applies everywhere, after one line asking for an upgrade.

The trailing line comes from the Workspace's Project list, and is left out, without a notice, when there are no other Projects or the list can't be read. Sessions inside a Repository or Managed Worktree, Project Ids given as arguments, and sessions outside every Workspace are unchanged.

## Consequences

- Loading another Project's Memories now relies on agents following the skill. Nothing checks that they do. A hook that loads a Project's Index on the first tool call in its folder is the fallback, to add only if agents often fail to load it.
- An agent that loads a Project mid-session sees the Memories that apply everywhere again.
- A root session with an older forge-workspaces loads less than before until it is upgraded, and says so.
