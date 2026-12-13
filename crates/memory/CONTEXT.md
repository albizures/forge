# Memory

The Memory context is the domain of the `forge-memory` **Tool**: it keeps facts that agents learn in
one session and need in later ones, until each reaches the docs or is dropped. It knows nothing of
folders, Workspaces or Records. Decisions are in its [ADRs](docs/adr/).

## Language

### Memories

**Memory**:
A fact learned in one session that another session should know and that neither the docs nor a Record
holds. It is provisional: it ends by being promoted into the docs or dropped.
_Avoid_: note, entry, lesson

**Memory Identifier**:
The number that names a **Memory**. It is never reused.

**Summary**:
The one line that states a **Memory**'s fact, and all that the **Index** shows of it.
_Avoid_: title, description

**Body**:
The optional Markdown detail of a **Memory**, read on demand.

**Index**:
The capped list of **Summaries** that a session starts with.

### Projects

**Project**:
What a body of work is about, named by a **Project Id**. It belongs to no Workspace and has no
folder, and forge-memory never resolves one from the cwd.
_Avoid_: repo, project folder

**Project Id**:
The one immutable identifier of a **Project**, chosen by the user and shared by convention with every
Tool that names Projects.
_Avoid_: Slug, Project Reference, project name

**Project Scope**:
The **Projects** a **Memory** applies to. Empty means everywhere.

### Use and age

**Confirmation**:
A deliberate statement that a later session relied on a **Memory** and it held. Reading one is not a
Confirmation.
_Avoid_: vote, use

**Unconfirmed**:
The state of a **Memory** that is neither **Stale** nor a **Promotion Candidate**.

**Promotion Candidate**:
The state of a **Memory** that is not **Stale** and has at least one **Confirmation**.

**Stale**:
The state of a **Memory** that was written or last confirmed, whichever is later, 30 days or more
ago, even if it has **Confirmations**.
