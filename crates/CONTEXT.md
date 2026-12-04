# Records

The Records context is the domain of the `forge-records` **Tool**: it tracks specs, tasks and other Records for a Workspace.

## Language

### Revision management (legacy)

These terms describe the current `forgeup`. They are superseded by the [Forgeup](./forgeup/CONTEXT.md) context's **Tool**, **Tool Manager**, **Profile** and **Tool Contract**, and are removed when the record system joins the Forge family.

**Forge Revision**:
An installed Forge build identified primarily by its source commit ID and optionally labelled with its release version.
_Avoid_: version, binary

**Active Forge Revision**:
The one user-wide selected Forge Revision that Forgeup has selected for use.
_Avoid_: current version, default version

**Forgeup**:
The independent `forgeup` program that registers Forge Revisions and selects the Active Forge Revision; it is not a Forge command-line interface.
_Avoid_: forgevm, forge launcher, forge CLI

**Revision Installation**:
An immutable Forgeup-owned snapshot and manifest for one Forge Revision that locates its CLI and daemon executables, endpoint, and isolated state.
_Avoid_: binary path, installation

**Source Label**:
An explicit immutable name that identifies the source of Forge Revisions and distinguishes independently built forks; its URL is descriptive metadata only.
_Avoid_: remote URL, source identity

**Revision Selector**:
A human reference to a Forge Revision, canonically its Source Label and full commit ID; a local-build label may be a unique alias.
_Avoid_: version, release version

**Revision State**:
The isolated persistent database, runtime information, and diagnostic logs associated with one Forge Revision. It outlives that Revision’s Installation unless explicitly purged.
_Avoid_: installation, global state

**Replacement Registration**:
An explicit Forgeup operation that replaces one Revision Installation under the same Revision Selector while retaining its Revision State unless the user requests a purge.
_Avoid_: update, ordinary registration

**Managed Daemon**:
The daemon process Forgeup owns for the Active Forge Revision. Manually launched daemons are not Managed Daemons.
_Avoid_: Forge daemon, server

**Manual Daemon**:
A Forge daemon launched outside Forgeup’s lifecycle and addressed only through an explicit endpoint override.
_Avoid_: alternate daemon, unmanaged server

**Endpoint Override**:
An explicit Forge CLI endpoint selection that bypasses the Active Forge Revision and its Managed Daemon.
_Avoid_: daemon selection, server configuration

**Revision Identity**:
The immutable build facts that attest a Forge Revision: full commit ID, clean or dirty state, Management Protocol, and build metadata. A Source Label is Forgeup registry metadata, not a build fact.
_Avoid_: source label, version, package version

**Management Protocol**:
The versioned Forge interface that lets Forgeup attest and control a Managed Daemon. It uses monotonic integer revisions: compatible additions retain a revision; incompatible changes introduce a new one. Revisions without a supported Management Protocol may only run manually.
_Avoid_: daemon API, server protocol

**Daemon Instance**:
One launch of a Managed Daemon, identified by a Forgeup-generated random instance ID that the daemon reports for ownership verification.
_Avoid_: revision, daemon version

### Records

**Forge Workspace**:
A Forge-owned boundary with a fixed filesystem root that groups Projects and Records.
_Avoid_: Managed Worktree, task workspace

**Project**:
A Forge-owned unit belonging to exactly one Forge Workspace, bound to one Repository through its Project Root, and to which Specs belong. Its immutable Slug is unique within that Forge Workspace.
_Avoid_: repo

**Repository**:
A local Git repository identified by its checkout, not by its remote address. Independent clones are distinct Repositories even when they share a remote; registration requires the Repository to have at least one configured Remote URL, but Repository identity has no cross-Project behavior currently.
_Avoid_: project, remote repository

**Worktree**:
A checked-out folder of a Repository. Only its main checkout may be a Project Root; linked Worktrees are not separate Projects.
_Avoid_: Forge Workspace, Project

**Managed Worktree**:
A Worktree that Forge creates and tracks, on an explicit command, for one Task with exactly one Project, at a fixed path under the Worktree Root. Forge never creates or removes one by itself, and a Managed Worktree never refuses a Task's start or completion.
_Avoid_: task checkout, Forge Workspace

**Worktree Claim**:
Forge's exclusive durable association of one eligible Record with one Managed Worktree. The claim prevents a second Managed Worktree for that Record.
_Avoid_: worktree assignment, checkout lock

**Task Branch**:
The branch checked out in a Task's Managed Worktree. It defaults to `feat/forge-<record-id>`. Forge does not own it, store its base or delete it.
_Avoid_: feature branch, worktree branch

**Worktree Root**:
The reserved folder within a Forge Workspace beneath which Forge groups Managed Worktrees by Project Slug and Record Identifier.
_Avoid_: Forge Workspace root, Project Root

**Project Setup Hook**:
An optional Project-configured shell command that the daemon runs in a Managed Worktree only during an explicit create, with no timeout. A failed hook leaves the worktree in place, and running create again reruns the hook.
_Avoid_: install command, bootstrap script

**Worktree Safety Assessment**:
Forge's local, offline evaluation of whether a Managed Worktree can be ordinarily removed: its checkout is clean, its HEAD is contained in a remote-tracking branch, and its Task is not In Progress, with the facts behind each.
_Avoid_: cleanup check, removal status

**Project Root**:
The main repository checkout folder registered for a Project within its Forge Workspace. Project Roots may nest or equal the Forge Workspace root, but cannot duplicate another Project Root or lie under any folder named `.forge`.
_Avoid_: Registered Folder, task checkout

**Remote URL**:
A Git remote endpoint configured for a local Repository. Registration requires a remote named `origin` and records its URL.
_Avoid_: repository identity

**Slug**:
An immutable, human-referenceable identifier for a Project, unique within its Forge Workspace. Outside a selected Forge Workspace, a Project reference identifies both its Forge Workspace and Slug.
_Avoid_: project name

**Record**:
Forge’s generic primary entity for representing work across multiple workflows, belonging to exactly one Forge Workspace. Its common capabilities form the foundation from which more specific Record types impose additional constraints.
_Avoid_: v1 entity

**Record Type**:
The immutable kind selected when a Record opens. Generic Record, Spec, Task, Wayfinder, Grilling, and Initiative are the Record Types.
_Avoid_: category, label

**Record Identifier**:
An opaque positive numeric identity that uniquely references a Record across Forge interfaces.
_Avoid_: record slug, record name

**Spec**:
A Record type that defines planned work for exactly one Project and may parent Tasks. While Open it is a draft: its Tasks cannot start. Tasks may be added to it while it is Open or In Progress; once Done it takes no new Tasks, but its unfinished Tasks can still start.
_Avoid_: specification, issue

**Task**:
A leaf Record type that represents a unit of work with exactly one Project when opened under a Project-scoped Wayfinder, selected from that Wayfinder's Project Scope; a Projectless Wayfinder's Task remains Projectless. It may also be opened under one Spec, from which it receives its Project Scope, or opened without a parent. Its membership and scope are immutable after opening.
_Avoid_: subtask, to-do

**Checkout**:
The folder where a **Task**'s work happens, recorded by path however it was created; Records keeps and reports it but never creates or removes it. A Task has at most one.
_Avoid_: worktree, workdir, claim

**Check**:
An optional, immutable note on any Record recording one named judgement: a name, a pass or fail verdict, text, an optional author and a time. For each name, compared trimmed and ignoring case, the newest Check is current. A Check never refuses or changes any operation.
_Avoid_: completion criterion, check runner

**Finding**:
An optional note on any Record describing one problem, Open or Resolved, with an optional author and append-only activity. Resolving and reopening each require an explanation. A Finding never refuses or changes any operation.
_Avoid_: review comment, blocker

**Initiative**:
A Workspace-owned coordination Record with zero or more Projects in its Project Scope. Specs and Wayfinders may belong to one Initiative without becoming its children.
_Avoid_: parent Spec, daemon-wide initiative

**Initiative Membership**:
A non-hierarchical Record Relationship attaching a Spec or Wayfinder to one Initiative in the same Forge Workspace.
_Avoid_: parentage, dependency

**Workflow Readiness**:
Whether an Open Record may start: every direct Prerequisite Record is Done and its parent Spec, if any, is not Open. `start` and `ready` apply the same rule.
_Avoid_: dispatchability

**Wayfinder**:
A planning-map Record type with zero or more Projects in its Project Scope within one Forge Workspace. It may parent Tasks and Grillings.
_Avoid_: plan, container

**Grilling**:
A human-in-the-loop decision Record type that is a leaf child of one Wayfinder. Its immutable Project Scope selects one or more Projects from a Project-scoped parent, or remains empty under a Projectless Wayfinder. It is included in the executable frontier only when a caller explicitly includes human-in-the-loop work.
_Avoid_: question, approval

**Comment**:
A non-blank free-text entry on a Record, optionally attributed to a free-text author. Its content cannot be edited, any Forge client may delete it, and it may be added even after its Record is Done.
_Avoid_: note, message

**Comment Identifier**:
An opaque stable numeric identity that uniquely references a Comment across Forge interfaces.
_Avoid_: comment number

**Record Update**:
A Forge-authored entry recorded atomically with one successful change to a Record, including Record opening, Body edits, lifecycle transitions including reopening, Relationship changes, Comment additions or deletions, and Check and Finding writes. It has a timestamp, a type, and only the type-specific references needed to identify the changed entity.
_Avoid_: event, activity

**Record Update Identifier**:
An opaque stable numeric identity that determines the order of Record Updates when timestamps are equal.
_Avoid_: update number

**Update Log**:
The ordered collection of Record Updates for one Record.
_Avoid_: history, audit log

**Record Status**:
A Record's lifecycle state: Open, In Progress, or Done. Start moves Open to In Progress; completion moves Open or In Progress to Done; reopen returns In Progress or Done to Open with an explanation. Forge stores no owner, and Done does not certify passing Checks.
_Avoid_: state

**Record Metadata**:
The structured attributes associated with a Record, conceptually analogous to a Markdown document’s frontmatter and distinct from its Body.
_Avoid_: frontmatter

**Record Body**:
The required, non-blank free-text, usually Markdown, content describing the work represented by a Record. It may be changed until the Record is Done.
_Avoid_: description

**Record Relationship**:
A typed association between two Records: parent/child, Waits-For, generated-by or Initiative membership. Its permitted changes and participant types are constrained by Record Type.
_Avoid_: link

**Waits-For Relationship**:
The only prerequisite relationship: a directed link from a Blocked Record to a Prerequisite Record. It refuses the Blocked Record's start until the Prerequisite Record is Done and never refuses completion. It can be added or removed only while the Blocked Record is Open.
_Avoid_: dependency, builds-on

**Generated-By Relationship**:
A directed, many-to-many provenance Record Relationship across Project Scopes within one Forge Workspace, from a generated Record to the Record whose work or output caused its creation; any Record Types may participate. It does not imply parenthood, dependency, or lifecycle control.
_Avoid_: generator link, derived from

**Blocked Record**:
The waiting endpoint of a Waits-For Relationship. It cannot start while any direct Prerequisite Record is not Done.
_Avoid_: dependent task, blocked task

**Prerequisite Record**:
The required endpoint of a Waits-For Relationship. Its completion satisfies that link for the Blocked Record.
_Avoid_: dependency, blocker

**Completion Resolution**:
A free-text explanation recorded when a Record becomes Done. It is required and nonblank when completing from Open, and optional from In Progress. Reopening copies it into the Update Log and clears it.
_Avoid_: outcome code

**Parent Record**:
A Record whose work includes the work represented by one or more Child Records through the parent/child Relationship kind. Completion requires every Child Record to be Done, with no override. A Spec shares its Project Scope with every Child Record; a Project-scoped Wayfinder's children select eligible non-empty subsets, while a Projectless Wayfinder's children inherit empty scope.
_Avoid_: container, owner

**Child Record**:
A Record that represents work forming part of a Parent Record’s work and may itself be a Parent Record.
_Avoid_: subtask

**Project Scope**:
The distinct zero or more Projects to which a Record’s work relates, explicitly selected and fixed when the Record is opened. An empty Project Scope identifies work outside any Project context but still within one Forge Workspace; a non-empty scope tells agents which Projects may supply relevant context or receive changes; Spec children inherit their parent's scope, while Wayfinder children inherit or select an eligible subset.
_Avoid_: project ownership, project assignment
