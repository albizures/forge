# Records

The Records context is the domain of the `forge-records` **Tool**: it tracks specs, tasks and other Records for a Workspace.
It keeps no folders and reads no git: the only facts it holds about a machine are Checkouts, kept as
opaque data. Decisions are in its [ADRs](docs/adr/).

## Language

### Records

**Workspace**:
A **Workspace Id** that partitions Records and groups **Projects**. It has no root, no display name
and no fact that only makes sense on one machine; a folder selects it through a **Workspace Marker**.
Adding one that is registered already changes nothing, so a resend is safe.
_Avoid_: Forge Workspace, workspace folder, task workspace

**Workspace Id**:
The one immutable identifier of a **Workspace**, chosen by the user and shared by convention with
every Tool that names Workspaces. It has no display name and is never renamed.
_Avoid_: Workspace name, Workspace slug, Workspace label

**Workspace Marker**:
The `.forge-records` file naming the **Workspace Id** for the folder tree beneath it. For
commands that open Records by scope, list them or manage Projects, the CLI selects the Workspace
from the nearest marker above the cwd, unless the caller names one. It holds only the id, so it may
be committed and serves every machine. The verb is link: `workspace link` writes a marker and
`workspace unlink` removes it.
_Avoid_: workspace file, link file, root marker

**Project**:
A **Slug** within exactly one **Workspace**, with an optional **Remote URL**, to which Specs belong.
It has no folder, and Records never resolves a Project from the cwd. The same word, and the same
**Project Reference**, name a Project in other Tools. Adding a Project again with the same
**Remote URL** changes nothing; another Remote URL is refused.
_Avoid_: repo, project folder

**Slug**:
An immutable, human-referenceable identifier for a **Project**, unique within its **Workspace** and
following the same rule as a **Workspace Id**.
_Avoid_: project name

**Project Reference**:
`<workspace-id>/<slug>`: the **Workspace Id** and **Slug** that name one **Project** from anywhere,
and the form agents pass between Tools. A bare Slug means the Project in the selected Workspace.
_Avoid_: project path, qualified slug, project key

**Remote URL**:
An optional label a caller gives a **Project**, usually the address of its git remote. Records
stores it as given and never checks it against git or anything else; two Projects may share one.
_Avoid_: repository identity, origin

**Record**:
Forge’s generic primary entity for representing work across multiple workflows, belonging to exactly one Workspace. Its common capabilities form the foundation from which more specific Record types impose additional constraints.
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
A **Task**'s record of where its work happens: a **Machine** plus the canonical absolute path of a
folder on it, however that folder was created. Records stores and reports it but never creates,
checks or removes the folder, which may be any that exists when it is set. A Task has at most one,
kept after it's Done; past Checkouts live in the **Update Log**.
_Avoid_: worktree, Managed Worktree, workdir, claim

**Machine**:
An opaque label naming the computer a **Checkout**'s path belongs to, by default the host's short
name. Records never interprets it.
_Avoid_: host, hostname, node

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
A non-hierarchical Record Relationship attaching a Spec or Wayfinder to one Initiative in the same Workspace.
_Avoid_: parentage, dependency

**Workflow Readiness**:
Whether an Open Record may start: every direct Prerequisite Record is Done and its parent Spec, if any, is not Open. `start` and `ready` apply the same rule.
_Avoid_: dispatchability

**Wayfinder**:
A planning-map Record type with zero or more Projects in its Project Scope within one Workspace. It may parent Tasks and Grillings.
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
A Forge-authored entry recorded atomically with one successful change to a Record, including Record opening, Body edits, lifecycle transitions including reopening, Relationship changes, Comment additions or deletions, Checkout changes, and Check and Finding writes. It has a timestamp, a type, and only the type-specific references needed to identify the changed entity.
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
A directed, many-to-many provenance Record Relationship across Project Scopes within one Workspace, from a generated Record to the Record whose work or output caused its creation; any Record Types may participate. It does not imply parenthood, dependency, or lifecycle control.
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
The distinct zero or more Projects to which a Record’s work relates, explicitly selected and fixed when the Record is opened. An empty Project Scope identifies work outside any Project context but still within one Workspace; a non-empty scope tells agents which Projects may supply relevant context or receive changes; Spec children inherit their parent's scope, while Wayfinder children inherit or select an eligible subset.
_Avoid_: project ownership, project assignment
