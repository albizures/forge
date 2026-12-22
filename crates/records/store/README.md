# Store database structure

`forge-records-store` implements the application's persistence boundary using SQLite.
This is a reference for the schema after initialization, including columns added
by migrations—not just the initial `CREATE TABLE` statements.

## Source of truth

- [`src/schema/`](src/schema/): the schema's DDL, one file per area, which a new database is
  created from in one transaction.
- [`src/database/`](src/database/): creating, checking, migrating and restoring the database file.
  [`src/database/open.rs`](src/database/open.rs) holds the schema number and its migrations, whose
  steps are in [`src/database/migration/`](src/database/migration/).
- [`src/lib.rs`](src/lib.rs): `SqliteStore` and the Record operations.
- [`src/projects.rs`](src/projects.rs): Projects and Project Scope's references to them.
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
  newest Check's ID is never reused. Record IDs are global within the database.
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

These two views describe the schema 4 tables. Boxes without attributes are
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

### 1. Projects and Records

```mermaid
erDiagram
    projects {
        TEXT id PK
        TEXT remote_url "NULL"
    }
    scheme_versions {
        TEXT name PK
        INTEGER version PK
        TEXT registered_at
        TEXT definition
        TEXT source "NULL"
    }
    records {
        INTEGER id PK
        TEXT record_type
        TEXT scheme_name FK
        INTEGER scheme_version FK
        TEXT body
        TEXT status
        TEXT completion_resolution "NULL"
        TEXT checkout_machine "NULL"
        TEXT checkout_path "NULL"
    }
    record_projects {
        INTEGER record_id PK,FK
        TEXT project_id PK,FK
    }
    record_relationships {
        INTEGER from_id PK,FK "Unique where behaviour is tree; with kind where group"
        INTEGER to_id PK,FK
        TEXT kind PK
        TEXT behaviour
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
        TEXT message "NULL; reopen explanation"
        TEXT previous_resolution "NULL; cleared by reopen"
        INTEGER check_id "NULL; no FK; survives Check deletion"
        INTEGER finding_id "NULL; no FK"
        TEXT from_machine "NULL"
        TEXT from_path "NULL"
        TEXT to_machine "NULL"
        TEXT to_path "NULL"
        TEXT project_id "NULL; no FK; survives Project removal"
    }
    record_comments {
        INTEGER id PK
        INTEGER record_id FK
        INTEGER created_at_millis
        TEXT author "NULL"
        TEXT body
    }

    projects ||--o{ record_projects : project_id
    scheme_versions ||--o{ records : "scheme_name, scheme_version"
    records ||--o{ record_projects : record_id
    records ||--o{ record_relationships : from_id
    records ||--o{ record_relationships : to_id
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
    }
    findings {
        INTEGER id PK "AUTOINCREMENT"
        INTEGER record_id FK
        TEXT state
    }
    finding_activities {
        INTEGER id PK "AUTOINCREMENT"
        INTEGER finding_id FK
        TEXT action
        TEXT message
        TEXT author "NULL"
        INTEGER created_at_millis
    }

    records ||--o{ checks : record_id
    records ||--o{ findings : record_id
    findings ||--o{ finding_activities : finding_id
```

## Projects

### `projects`

| Column | Type / constraint |
| --- | --- |
| `id` | TEXT, PK, 1 to 64 characters; the Project Id, whose rule is checked by application code |
| `remote_url` | TEXT?; a label stored as typed, never checked and not unique |

Project Scope refers to `id`, and a trigger prohibits updates to it. A Project has no folder.

## Record Schemes

### `scheme_versions`

| Column | Type / constraint |
| --- | --- |
| `name` | TEXT, PK; the Record Scheme, `default` in v1 |
| `version` | INTEGER, PK, from 1 |
| `registered_at` | TEXT; UTC, as ISO 8601 |
| `definition` | TEXT; the canonical JSON every rule reads |
| `source` | TEXT?; the Scheme file as registered, null for `default@1` |

Every database has `default@1`, inserted from the frozen
`forge_records_app::scheme::DEFAULT_1_JSON` when the database is created or migrated to schema 3.
A trigger rejects all row updates: a Scheme Version never changes.

## Records, scope, and history

### `records`

| Column | Type / constraint |
| --- | --- |
| `id` | INTEGER, PK |
| `record_type` | TEXT; a type its Scheme Version declares |
| `scheme_name`, `scheme_version` | TEXT, INTEGER; FK → `scheme_versions`, fixed when it opens |
| `body` | TEXT |
| `status` | TEXT: `open`, `in_progress`, `done` |
| `completion_resolution` | TEXT?; cleared on reopen into the `reopened` Update |
| `checkout_machine` | TEXT?; the Checkout Machine, nonblank |
| `checkout_path` | TEXT?; the Checkout path, nonempty |

Types, Capabilities, lifecycle rules, and completion semantics are enforced by
repository/application code from the Record's Scheme Version. The two Checkout columns are both set
or both null; which types hold one is for the Scheme Version. The path is stored as the CLI sent
it, and nothing checks the folder.

### `record_projects`

- `record_id INTEGER`, FK → `records.id`.
- `project_id TEXT`, FK → `projects.id`.
- Composite PK: `(record_id, project_id)`.

Represents a Record's Project scope, including multi-Project Records. A Record
with no rows here is Projectless, and stays so. Adding a Project to a Record that isn't Done
inserts a row and removing one deletes it, but never the last; a trigger rejects all updates to these
rows.
A Project named here cannot be removed: `project remove` refuses it in the same transaction, and the
foreign key backs that up.

### `record_relationships`

| Column | Type / constraint |
| --- | --- |
| `from_id` | INTEGER, FK → `records.id` |
| `to_id` | INTEGER, FK → `records.id` |
| `kind` | TEXT; a Relationship Kind, such as `child-of`, `waits-for`, `generated-by`, `part-of` |
| `behaviour` | TEXT: `tree`, `prerequisite`, `group`, `origin` |

Composite PK: `(from_id, to_id, kind)`. A link is read from its dependent side: `from_id` is the
child of a `tree` Kind, the waiting Record of a `prerequisite` Kind, the member of a `group` Kind
and the generated Record of an `origin` Kind. A Kind keeps its Behaviour on a Board forever, so
each link stores it.

`record_tree_parent` uniquely indexes `from_id` where `behaviour = 'tree'`, allowing one parent
across every tree Kind. `record_group_membership` uniquely indexes `(from_id, kind)` where
`behaviour = 'group'`, allowing one group per member per group Kind.
A trigger rejects all row updates.
Cycle checks, allowed endpoint types, and hierarchy/scope compatibility are
repository/application rules rather than SQL checks.

### `record_updates`

| Column | Type / constraint |
| --- | --- |
| `id` | INTEGER, PK |
| `record_id` | INTEGER, FK → `records.id` |
| `created_at_millis` | INTEGER |
| `kind` | TEXT: `created`, `body-edited`, `status-transition`, `relationship-added`, `relationship-removed`, `comment-added`, `comment-deleted`, `reopened`, `check-added`, `check-deleted`, `finding-raised`, `finding-resolved`, `finding-reopened`, `checkout`, `project-added`, `project-removed` |
| `from_status`, `to_status` | TEXT? |
| `related_record_id` | INTEGER?, FK → `records.id` |
| `comment_id` | INTEGER?, deliberately no FK |
| `relationship_kind` | TEXT?; the Kind's name, null on entries older than ADR-0004 |
| `message` | TEXT?; the explanation of a `reopened` Update |
| `previous_resolution` | TEXT?; the Completion Resolution a `reopened` Update cleared |
| `check_id` | INTEGER?, deliberately no FK; used by `check-added` and `check-deleted` |
| `finding_id` | INTEGER?, deliberately no FK; used by the `finding-*` kinds |
| `from_machine`, `from_path` | TEXT?; a `checkout` Update's previous Checkout, null when there was none |
| `to_machine`, `to_path` | TEXT?; a `checkout` Update's new Checkout, null when cleared |
| `project_id` | TEXT?, deliberately no FK; the Project a `project-added` or `project-removed` Update names |

Stores durable update history. Each Check and Finding write and its Update are
written in the same transaction; a `check-deleted` Update keeps only the ID. A comment reference can survive deletion of the
comment itself. Status fields have no SQL enum check. Each side of a Checkout is both set or both
null, and only a `checkout` Update has one. A `project-added` or `project-removed` Update always has a
`project_id`, and no other does. It is history: the Project may have been removed since. `record project
add` and `record project remove` write them in the transaction that adds or deletes the
`record_projects` row.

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
| `checks` | `id INTEGER` PK AUTOINCREMENT, `record_id INTEGER` FK → `records.id`, `name TEXT`, `verdict TEXT` in `pass`, `fail`, `message TEXT`, `author TEXT?`, `created_at_millis INTEGER` |
| `findings` | `id INTEGER` PK AUTOINCREMENT, `record_id INTEGER` FK → `records.id`, `state TEXT` in `open`, `resolved` |
| `finding_activities` | `id INTEGER` PK AUTOINCREMENT, `finding_id INTEGER` FK → `findings.id`, `action TEXT` in `raise`, `resolve`, `reopen`, `message TEXT`, `author TEXT?`, `created_at_millis INTEGER` |

`checks_of_record`, `findings_of_record` and `activities_of_finding` index
`(owner, id)`. A Check row is deleted on `check delete`.
A Finding's text, author and time are those of its first activity; its `state`
changes only by `resolve` and `reopen`. The current verdict per name (trimmed,
case ignored) is the newest Check's; it is computed on read.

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
