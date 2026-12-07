# Store database structure

`forge-records-store` implements the application's persistence boundary using SQLite.
This is a reference for the schema after initialization, including columns added
by migrations—not just the initial `CREATE TABLE` statements.

## Source of truth

- [`src/schema/`](src/schema/): the schema's DDL, one file per area, which a new database is
  created from in one transaction.
- [`src/database/`](src/database/): creating, checking, migrating and restoring the database file.
  [`src/database/open.rs`](src/database/open.rs) holds the schema number and its migrations.
- [`src/lib.rs`](src/lib.rs): `SqliteProjectRepository` and the Record operations.
- [`src/workspaces.rs`](src/workspaces.rs) and [`src/projects.rs`](src/projects.rs): Workspaces,
  Projects and Project Scope's references to them.
- [`src/record_workspaces.rs`](src/record_workspaces.rs): Record ownership and cross-Workspace
  guards.
- [`src/checks.rs`](src/checks.rs): Check and Finding notes on any Record.
- [`src/lifecycle.rs`](src/lifecycle.rs): `start`, `done` and `reopen`, each in
  one writer transaction that reads only what may refuse the move.

Keep this reference in sync when those schema definitions change. What the data means is in the
[forge-records user guide](../README.md) and its [glossary](../CONTEXT.md); how the daemon opens,
migrates, backs up and refuses the database is in the guide's
[Restore a backup](../README.md#restore-a-backup) and [Roll back](../README.md#roll-back).

## Storage conventions

- Foreign-key enforcement is enabled on repository connections.
- `TEXT` stores identifiers, paths, bodies, enum values, and serialized JSON;
  `INTEGER` stores numeric IDs, counters, timestamps, and boolean flags.
- `*_at_millis`, `*_until_millis`, and deadline timestamps are Unix epoch
  milliseconds; timeout/backoff/grace fields are durations in milliseconds.
- Below, `?` means nullable; otherwise columns are `NOT NULL`, except the SQLite
  integer primary keys named `singleton` (which have no explicit `NOT NULL`).
  `PK`, `FK`, and `UNIQUE` describe database constraints.
- Integer `id` primary keys use SQLite rowid allocation. Only `checks`,
  `findings` and `finding_activities` declare `AUTOINCREMENT`, so a deleted
  newest Check's ID is never reused. Record IDs are global within the database, not
  numbered separately per Workspace.
- Foreign keys use SQLite's default delete behavior unless stated otherwise.
  Most references do **not** cascade.
- Triggers and repository validation also enforce invariants.

## Forced completion evidence

Forced completion is gone; `forced_completions` is read-only history that
`record show` would report. Nothing writes it, so it stays empty in a database made by
forge-records. `src/completion.rs` only reads it:

| Column | Type / constraint |
| --- | --- |
| `record_id` | INTEGER PK, FK → `records(id)` |
| `update_id` | INTEGER UNIQUE, FK → `record_updates(id)` |
| `actor` | nonblank TEXT; existing operator authority attribution |
| `resolution` | nonblank TEXT; supplied Completion Resolution |
| `bypassed_gates_json` | TEXT; array of transaction-time `{code, message}` workflow denials |

The row's presence is the forced marker. The linked Update supplies its timestamp
and original status transition. Ordinary completions have no row, and nothing
writes new rows.

## Entity Relationship Diagrams

These two views describe the schema 1 tables. Boxes without attributes are
references to a table defined in another view, not incomplete definitions.

- Attribute comments beginning with `NULL` mark nullable columns. All other
  attributes are nonnullable (including SQLite integer primary keys).
- `PK` marks primary-key membership; multiple `PK` attributes form one composite
  key. `FK` marks foreign-key membership. `UK` marks a single-column unique key;
  composite and partial unique indexes are annotated separately.
- Each edge represents a declared foreign key, not an application-level
  association. Crow's-foot notation: `||` = exactly one, `o|` = zero or one,
  `o{` = zero or many. Nullable foreign keys make the referenced entity optional.
- Defaults, enum/check constraints and triggers remain in the
  table reference below to keep the diagrams readable.

### 1. Workspaces, Projects, and Records

```mermaid
erDiagram
    workspaces {
        TEXT id PK
    }
    projects {
        TEXT workspace_id PK,FK
        TEXT slug PK
        TEXT remote_url "NULL"
    }
    records {
        INTEGER id PK
        TEXT record_type
        TEXT workspace_id FK
        TEXT body
        TEXT status
        TEXT completion_resolution "NULL"
        TEXT checkout_machine "NULL"
        TEXT checkout_path "NULL"
    }
    record_projects {
        INTEGER record_id PK,FK
        TEXT workspace_id PK,FK
        TEXT project_slug PK,FK
    }
    record_relationships {
        INTEGER from_id PK,FK "Unique where kind is initiative"
        INTEGER to_id PK,FK
        INTEGER parent_id FK "NULL"
        INTEGER child_id FK,UK "NULL"
        TEXT kind PK
    }
    record_updates {
        INTEGER id PK
        INTEGER record_id FK
        INTEGER created_at_millis
        TEXT kind
        TEXT from_status "NULL"
        TEXT to_status "NULL"
        INTEGER related_record_id FK "NULL"
        INTEGER comment_id "NULL; no FK; survives comment deletion"
        TEXT relationship_kind "NULL"
        INTEGER assessment_id "NULL; no FK"
        INTEGER finding_activity_id "NULL; no FK"
        TEXT message "NULL; reopen explanation"
        TEXT previous_resolution "NULL; cleared by reopen"
        INTEGER check_id "NULL; no FK; survives Check deletion"
        INTEGER finding_id "NULL; no FK"
        TEXT from_machine "NULL"
        TEXT from_path "NULL"
        TEXT to_machine "NULL"
        TEXT to_path "NULL"
    }
    record_comments {
        INTEGER id PK
        INTEGER record_id FK
        INTEGER created_at_millis
        TEXT author "NULL"
        TEXT body
    }

    workspaces ||--o{ projects : workspace_id
    workspaces ||--o{ records : workspace_id
    projects ||--o{ record_projects : "workspace_id, project_slug"
    records ||--o{ record_projects : record_id
    records ||--o{ record_relationships : from_id
    records ||--o{ record_relationships : to_id
    records o|--o{ record_relationships : parent_id
    records o|--o| record_relationships : child_id
    records ||--o{ record_updates : record_id
    records o|--o{ record_updates : related_record_id
    records ||--o{ record_comments : record_id
```

### 2. Checks and Findings

`records` refers to view 1.

```mermaid
erDiagram
    checks {
        INTEGER id PK "AUTOINCREMENT"
        INTEGER record_id FK
        TEXT name
        TEXT verdict
        TEXT message
        TEXT author "NULL"
        INTEGER created_at_millis
        TEXT labels "JSON"
        INTEGER invalidated
        INTEGER migrated
    }
    findings {
        INTEGER id PK "AUTOINCREMENT"
        INTEGER record_id FK
        TEXT state
        TEXT labels "JSON"
        INTEGER migrated
    }
    finding_activities {
        INTEGER id PK "AUTOINCREMENT"
        INTEGER finding_id FK
        TEXT action
        TEXT message
        TEXT author "NULL"
        INTEGER created_at_millis
        TEXT labels "JSON"
    }

    records ||--o{ checks : record_id
    records ||--o{ findings : record_id
    findings ||--o{ finding_activities : finding_id
```

## Workspaces and Projects

### `workspaces`

| Column | Type / constraint |
| --- | --- |
| `id` | TEXT, PK, 1 to 64 characters; the id rule is checked by application code |

A Workspace is its Workspace Id and nothing else. A trigger prevents updates to `id`.

### `projects`

| Column | Type / constraint |
| --- | --- |
| `workspace_id` | TEXT, FK → `workspaces.id`, ON DELETE RESTRICT |
| `slug` | TEXT, 1 to 64 characters; the id rule is checked by application code |
| `remote_url` | TEXT?; a label stored as typed, never checked and not unique |

The composite PK `(workspace_id, slug)` is the Project's identity: Slugs are
unique per Workspace, and Project Scope refers to the pair. A trigger prohibits
updates to `workspace_id` or `slug`. A Project has no folder.

## Records, scope, and history

### `records`

| Column | Type / constraint |
| --- | --- |
| `id` | INTEGER, PK |
| `record_type` | TEXT: `generic`, `spec`, `task`, `wayfinder`, `grilling`, `initiative` |
| `workspace_id` | TEXT, FK → `workspaces.id`, ON DELETE RESTRICT |
| `body` | TEXT |
| `status` | TEXT: `open`, `in_progress`, `done` |
| `completion_resolution` | TEXT?; cleared on reopen into the `reopened` Update |
| `checkout_machine` | TEXT?; a Task's Checkout Machine, nonblank |
| `checkout_path` | TEXT?; a Task's Checkout path, nonempty |

`workspace_records` indexes `(workspace_id, id)`. Triggers require ownership on
insert and prevent Workspace changes. Type applicability, lifecycle rules,
and completion semantics are enforced by repository/application code. The two Checkout
columns are both set or both null, and only a Task has them; the path is stored as the CLI sent
it, and nothing checks the folder.

### `record_projects`

- `record_id INTEGER`, FK → `records.id`.
- `workspace_id TEXT`, `project_slug TEXT`, FK → `projects (workspace_id, slug)`.
- Composite PK: `(record_id, workspace_id, project_slug)`.

Represents a Record's Project scope, including multi-Project Records. A Record
with no rows here still belongs to a Workspace. An insert trigger rejects
a `workspace_id` other than the Record's; an update trigger rejects all updates
to these rows. A Project named here cannot be removed: `project remove` refuses
it in the same transaction, and the foreign key backs that up.

### `record_relationships`

| Column | Type / constraint |
| --- | --- |
| `from_id` | INTEGER, FK → `records.id` |
| `to_id` | INTEGER, FK → `records.id` |
| `parent_id` | INTEGER?, FK → `records.id` |
| `child_id` | INTEGER?, FK → `records.id`, UNIQUE |
| `kind` | TEXT: `parent-child`, `waits-for`, `generated-by`, `initiative` |

Composite PK: `(from_id, to_id, kind)`. Direction is child → parent for
`parent-child`, waiting → prerequisite for `waits-for`, generated Record →
source for `generated-by`, and member → Initiative for `initiative`.
`parent_id` and `child_id` support hierarchy constraints; non-hierarchy links use
nulls. The unique `child_id` permits at most one parent per child.

`record_initiative_membership` uniquely indexes `from_id` where
`kind = 'initiative'`, allowing at most one Initiative membership per Record.
Triggers reject cross-Workspace endpoints on insert and all row updates.
Cycle checks, allowed endpoint types, and hierarchy/scope compatibility are
repository/application rules rather than SQL checks.

### `record_updates`

| Column | Type / constraint |
| --- | --- |
| `id` | INTEGER, PK |
| `record_id` | INTEGER, FK → `records.id` |
| `created_at_millis` | INTEGER |
| `kind` | TEXT: `created`, `body-edited`, `status-transition`, `relationship-added`, `relationship-removed`, `comment-added`, `comment-deleted`, `check-assessed`, `check-invalidated`, `finding-activity` and `execution-mode-changed` (history only), `reopened`, `check-added`, `check-deleted`, `finding-raised`, `finding-resolved`, `finding-reopened`, `checkout` |
| `from_mode`, `to_mode` | TEXT?, historical mode-change old/new values |
| `mode_actor`, `mode_message` | TEXT?, historical attributed mode-change explanation |
| `from_status`, `to_status` | TEXT? |
| `related_record_id` | INTEGER?, FK → `records.id` |
| `comment_id` | INTEGER?, deliberately no FK |
| `relationship_kind` | TEXT?: `parent-child`, `depends-on` (older entries only), `waits-for`, `generated-by`, `initiative` |
| `assessment_id` | INTEGER?, deliberately no FK; used by the historical `check-assessed` and `check-invalidated`; equal to the migrated Check's ID |
| `finding_activity_id` | INTEGER?, deliberately no FK; used by the historical `finding-activity` |
| `message` | TEXT?; the explanation of a `reopened` Update |
| `previous_resolution` | TEXT?; the Completion Resolution a `reopened` Update cleared |
| `check_id` | INTEGER?, deliberately no FK; used by `check-added` and `check-deleted` |
| `finding_id` | INTEGER?, deliberately no FK; used by the `finding-*` kinds |
| `from_machine`, `from_path` | TEXT?; a `checkout` Update's previous Checkout, null when there was none |
| `to_machine`, `to_path` | TEXT?; a `checkout` Update's new Checkout, null when cleared |

Stores durable update history. Each Check and Finding write and its Update are
written in the same transaction; a `check-deleted` Update keeps only the ID. A comment reference can survive deletion of the
comment itself. Status fields have no SQL enum check. Each side of a Checkout is both set or both
null, and only a `checkout` Update has one.

### `record_comments`

- `id INTEGER`, PK.
- `record_id INTEGER`, FK → `records.id`.
- `created_at_millis INTEGER`.
- `author TEXT?`.
- `body TEXT`.

## Checks and Findings

Optional notes on any Record. DDL: [`src/schema/notes.sql`](src/schema/notes.sql).

| Table | Columns and keys |
| --- | --- |
| `checks` | `id INTEGER` PK AUTOINCREMENT, `record_id INTEGER` FK → `records.id`, `name TEXT`, `verdict TEXT` in `pass`, `fail`, `message TEXT`, `author TEXT?`, `created_at_millis INTEGER`, `labels TEXT` (JSON array of `{name, value}`, default `[]`), `invalidated INTEGER` 0/1, `migrated INTEGER` 0/1 |
| `findings` | `id INTEGER` PK AUTOINCREMENT, `record_id INTEGER` FK → `records.id`, `state TEXT` in `open`, `resolved`, `labels TEXT`, `migrated INTEGER` 0/1 |
| `finding_activities` | `id INTEGER` PK AUTOINCREMENT, `finding_id INTEGER` FK → `findings.id`, `action TEXT` in `raise`, `resolve`, `reopen`, `note` (migrated only), `message TEXT`, `author TEXT?`, `created_at_millis INTEGER`, `labels TEXT` |

`checks_of_record`, `findings_of_record` and `activities_of_finding` index
`(owner, id)`. A Check row is deleted on `check delete`, except a migrated one.
A Finding's text, author and time are those of its first activity; its `state`
changes only by `resolve` and `reopen`. The current verdict per name (trimmed,
case ignored) is the newest Check's, absent if that Check is `invalidated`;
it is computed on read.

## Inspecting an existing database safely

Use a read-only connection, with the daemon stopped or on a copy of the database, never one that
writes to it:

```sh
sqlite3 -readonly ~/.local/share/forge/profiles/default/records/records.sqlite3 '.schema'
sqlite3 -readonly ~/.local/share/forge/profiles/default/records/records.sqlite3 'PRAGMA table_info(records);'
sqlite3 -readonly ~/.local/share/forge/profiles/default/records/records.sqlite3 'PRAGMA foreign_key_list(record_projects);'
sqlite3 -readonly ~/.local/share/forge/profiles/default/records/records.sqlite3 'PRAGMA index_list(record_relationships);'
```

The database is `records.sqlite3` in the daemon's directory: the Profile's under forgeup, as above,
or the `--dir` of a [standalone](../README.md#standalone) daemon.
