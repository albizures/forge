# Records

The Records context is the domain of the `forge-records` **Tool**: it tracks specs, tasks and other Records for one Profile.
It keeps no folders and reads no git: the only facts it holds about a machine are Checkouts, kept as
opaque data. Decisions are in its [ADRs](docs/adr/).

## Language

### Records

**Project**:
What a body of work is about, named by a **Project Id** and optionally labelled with a
**Remote URL**. It belongs to no Workspace and has no folder, and Records never resolves one from the
cwd.
_Avoid_: repo, project folder

**Project Id**:
The one immutable identifier of a **Project**, chosen by the user and shared by convention with every
Tool that names Projects.
_Avoid_: Slug, Project Reference, project name

**Remote URL**:
An optional label a caller gives a **Project**, usually the address of its git remote. Records
stores it as given and never checks it against git or anything else; two Projects may share one.
_Avoid_: repository identity, origin

**Board**:
All Records of one Profile. In v1 it has exactly one Record Scheme.
_Avoid_: tracker, database

**Record**:
Forge’s generic primary entity for representing work across multiple workflows. What a Record may do beyond the fixed lifecycle comes from its Record Type in the Scheme Version it is pinned to.
_Avoid_: v1 entity

**Record Type**:
A kind of Record declared in a Scheme Version, with its Capabilities and settings. It is chosen when a Record opens and is immutable. A type name is the same Record Type in every version of a Scheme, though its Capabilities and allowed Relationships may differ by version.
_Avoid_: category, label

**Record Identifier**:
An opaque positive numeric identity that uniquely references a Record across Forge interfaces. Text for people names the Record Type beside it, as in "Spec 123"; the type is not part of the identity.
_Avoid_: record slug, record name

**Spec**:
A Record Type of the Built-in Scheme that defines planned work for exactly one Project and may parent Tasks. It is a Draft Type: while it is Open, its Tasks cannot start. Tasks may be added to it while it is Open or In Progress; once Done it takes no new Tasks, but its unfinished Tasks can still start.
_Avoid_: specification, issue

**Task**:
A leaf Record Type of the Built-in Scheme that represents a unit of work with at most one Project and the Checkout Capability. It may be opened under one Spec or one Wayfinder, taking its Project Scope from its parent, or opened without a parent. Its membership and scope are immutable after opening.
_Avoid_: subtask, to-do

**Checkout**:
A Record's record of where its work happens, available when its type has the Checkout Capability: a
**Machine** plus the canonical absolute path of a folder on it, however that folder was created.
Records stores and reports it but never creates, checks or removes the folder, which may be any that
exists when it is set. A Record has at most one, kept after it's Done; past Checkouts live in the
**Update Log**.
_Avoid_: worktree, Managed Worktree, workdir, claim

**Machine**:
An opaque label naming the computer a **Checkout**'s path belongs to, by default the host's short
name. Records never interprets it.
_Avoid_: host, hostname, node

**Check**:
An optional, immutable note on a Record whose type has the Checks Capability, recording one named judgement: a name, a pass or fail verdict, text, an optional author and a time. For each name, compared trimmed and ignoring case, the newest Check is current. A Check never refuses or changes any operation.
_Avoid_: completion criterion, check runner

**Finding**:
An optional note on a Record whose type has the Findings Capability, describing one problem, Open or Resolved, with an optional author and append-only activity. Resolving and reopening each require an explanation. A Finding never refuses or changes any operation.
_Avoid_: review comment, blocker

**Initiative**:
A coordination Record Type of the Built-in Scheme with zero or more Projects in its Project Scope. Specs and Wayfinders may belong to one Initiative without becoming its children.
_Avoid_: parent Spec, daemon-wide initiative

**Initiative Membership**:
The Built-in Scheme's Relationship Kind on `group`, named `part-of`, attaching a Spec or Wayfinder to one Initiative. A member belongs to one group per Kind.
_Avoid_: parentage, dependency

**Workflow Readiness**:
Whether an Open Record may start: every direct Prerequisite Record is Done, and no parent whose type is a Draft Type is still Open. `start` and `ready` apply the same rule.
_Avoid_: dispatchability

**Wayfinder**:
A planning-map Record Type of the Built-in Scheme with zero or more Projects in its Project Scope. It may parent Tasks and Grillings.
_Avoid_: plan, container

**Grilling**:
A human-in-the-loop decision Record Type of the Built-in Scheme that is a leaf child of one Wayfinder; it is Parent Required. Its Project Scope selects one or more Projects from a Project-scoped parent, or remains empty under a Projectless Wayfinder. Its Ready Group is human-in-the-loop, so `ready` lists it only when a caller asks for that work.
_Avoid_: question, approval

**Comment**:
A non-blank free-text entry on a Record, optionally attributed to a free-text author. Every Record has Comments, whatever its type. Its content cannot be edited, any Forge client may delete it, and it may be added even after its Record is Done.
_Avoid_: note, message

**Comment Identifier**:
An opaque stable numeric identity that uniquely references a Comment across Forge interfaces.
_Avoid_: comment number

**Record Update**:
A Forge-authored entry recorded atomically with one successful change to a Record, including Record opening, Body edits, lifecycle transitions including reopening, Relationship changes, Project Scope changes, Comment additions or deletions, Checkout changes, and Check and Finding writes. It has a timestamp, a type, and only the type-specific references needed to identify the changed entity.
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
A directed association between two Records through a Relationship Kind. It is allowed between the Record Types its Kind names in the deciding Scheme Version, and its permitted changes follow the Kind's Relationship Behaviour.
_Avoid_: link

**Waits-For Relationship**:
The Built-in Scheme's prerequisite Kind: a directed link from a Blocked Record to a Prerequisite Record. A Scheme Version has at most one prerequisite Kind. It refuses the Blocked Record's start until the Prerequisite Record is Done and never refuses completion. It can be added or removed only while the Blocked Record is Open.
_Avoid_: dependency, builds-on

**Generated-By Relationship**:
A directed, many-to-many provenance Record Relationship across Project Scopes, from a generated Record to the Record whose work or output caused its creation. It is the Built-in Scheme's Kind on `origin`, and in the Built-in Scheme any Record Types may participate. It does not imply parenthood, dependency, or lifecycle control.
_Avoid_: generator link, derived from

**Blocked Record**:
The waiting endpoint of a Relationship Kind on `prerequisite`. It cannot start while any direct Prerequisite Record is not Done.
_Avoid_: dependent task, blocked task

**Prerequisite Record**:
The required endpoint of a Relationship Kind on `prerequisite`. Its completion satisfies that link for the Blocked Record.
_Avoid_: dependency, blocker

**Completion Resolution**:
A free-text explanation recorded when a Record becomes Done. It is required and nonblank when completing from Open, and optional from In Progress. Reopening copies it into the Update Log and clears it.
_Avoid_: outcome code

**Parent Record**:
A Record whose work includes the work represented by one or more Child Records through a Relationship Kind on `tree`; the Built-in Scheme's is `child-of`. Completion requires every Child Record to be Done, with no override, and a Done Record never gains a child. A Child Record's Project Scope is a subset of its parent's, non-empty when the parent's is, and defaults to the parent's.
_Avoid_: container, owner

**Child Record**:
A Record that represents work forming part of a Parent Record’s work and may itself be a Parent Record. It has at most one parent across every Kind on `tree`.
_Avoid_: subtask

**Project Scope**:
The distinct zero or more Projects to which a Record’s work relates, explicitly selected when the Record is opened. Until the Record is Done, Projects may be added or removed, but a Projectless Record stays Projectless and a scope never becomes empty. An empty Project Scope identifies work outside any Project context; a non-empty scope tells agents which Projects may supply relevant context or receive changes. A Child Record's scope is always a subset of its parent's, and its type's Project Count limits how many Projects it holds.
_Avoid_: project ownership, project assignment

### Record Schemes

**Record Scheme**:
A named set of Record Types, their Capabilities and the Relationship Kinds allowed between them, registered on a Board in numbered Scheme Versions. It holds structure only: it chooses from the Capabilities, settings and Relationship Behaviours Forge provides and never expresses conditions or rules.
_Avoid_: config, schema, type scheme, workflow

**Scheme Version**:
One immutable, numbered registration of a Record Scheme, written `name@N` and stored on the Board. It is registered by the user from a Scheme file, and Forge numbers it. Every Record is pinned to exactly one, chosen when it opens.
_Avoid_: revision, snapshot, schema version

**Current Scheme Version**:
The Board's latest Scheme Version. New Records are pinned to it, except a child opened under a Record whose type or relationship it no longer allows.
_Avoid_: active version, head, latest config

**Built-in Scheme**:
The Record Scheme named `default` that Forge provides. Version 1 holds the six Record Types Generic Record, Spec, Task, Wayfinder, Grilling and Initiative. Version 1 is frozen; Forge never registers further versions on a Board.
_Avoid_: default config, base scheme

**Capability**:
An optional feature of Records that a Record Type turns on in its Scheme Version: Checks, Findings or Checkout.
_Avoid_: feature, module, permission

**Project Count**:
How many Projects a Record Type allows in a Record's Project Scope: any, at most one, or exactly one.
_Avoid_: project limit, cardinality

**Ready Group**:
Which listing of `ready` includes a Record Type: work (always), human-in-the-loop, planning, or never.
_Avoid_: frontier class, ready flag

**Draft Type**:
A Record Type whose Open Records keep their children from starting.
_Avoid_: gated type, blocking parent

**Parent Required**:
A Record Type setting saying that its Records open only under a parent.
_Avoid_: mandatory parent, orphan rule

**Relationship Behaviour**:
One of the four fixed relationship semantics Forge provides (tree, prerequisite, group, origin), on which every Relationship Kind is built.
_Avoid_: relationship type, relationship rule

**Relationship Kind**:
A named relationship declared in a Scheme Version, built on one Relationship Behaviour and naming the pairs of Record Types it may join, read from the dependent side, such as `child-of` on `tree`. A Kind name keeps its Behaviour on a Board forever. Users type it and the Update Log stores it (ADR-0004).
_Avoid_: relationship type, link type
