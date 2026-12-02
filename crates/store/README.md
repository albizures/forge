# Store database structure

`forge-store` implements the application's persistence boundary using SQLite.
This is a reference for the schema after initialization, including columns added
by migrations—not just the initial `CREATE TABLE` statements.

## Source of truth

- [`src/lib.rs`](src/lib.rs): `SqliteProjectRepository::from_connection`,
  `migrate_*` functions, and repository operations.
- [`src/workspaces.rs`](src/workspaces.rs): Workspace ownership and Project identity.
- [`src/upgrade.rs`](src/upgrade.rs): the explicit offline upgrade: frozen schema 20
  contract validation, consistent snapshots and the one step, 20 → 21
  ([`src/upgrade/v020_to_v021.rs`](src/upgrade/v020_to_v021.rs)). See
  [Upgrading from schema 20](#upgrading-from-schema-20).
  See [Revision State upgrades](../../docs/state-upgrades.md) for orchestration.
- [`src/record_workspaces.rs`](src/record_workspaces.rs): Record ownership,
  cross-Workspace guards, and update-history migration.
- [`src/checks.rs`](src/checks.rs): Check and Finding notes on any Record, with
  their DDL in [`src/schema/notes.sql`](src/schema/notes.sql).
- [`src/lifecycle.rs`](src/lifecycle.rs): `start`, `done` and `reopen`, each in
  one writer transaction that reads only what may refuse the move.
- [`src/workspace_dispatch.rs`](src/workspace_dispatch.rs): the Workspace dispatch
  binding that the Assignment binding trigger still reads.

Keep this reference in sync when those schema definitions change. Domain behavior
is documented separately in [Records](../../docs/records.md),
[Workspaces](../../docs/workspaces.md), and Dispatcher.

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
- Ordinary repository opening accepts only the current marked schema revision.
  Triggers and repository validation also enforce invariants. Explicit managed
  copy-and-upgrade targets revision 21 from revision 20 (or 21, as a same-schema
  transfer); unsupported stores are rejected without automatic conversion or reset.

## Upgrading from schema 20

Schema 21 is the current revision. Schema 20 is the only older source, frozen as one
SQL contract in [`src/upgrade/schema20.sql`](src/upgrade/schema20.sql). A store at
schema 19 or older is refused with a pointer to Forge's Stop revision (`56cd147`),
which upgrades it to schema 20 first. A schema 21 source transfers as it is.

The step runs on a staging copy, never on the source, in one exclusive transaction.

- **Refusals** (schema 20 sources only, each naming its rows): an open Assignment
  (`agent_assignments.closed_at_millis IS NULL`), an unretired Assignment resource
  (`agent_assignment_resources.retired_at_millis IS NULL`) and a live dispatch scan
  lease (`agent_dispatch_configuration.scan_lease_until_millis` in the future).
  Worktree Claims in any state, open attempts, Dispatch Holds and unfinished Tasks
  do not refuse.
- **Dropped**, with their rows: `agent_dispatch_configuration`,
  `dispatch_provider_generation`, `project_agent_dispatch_configuration`,
  `workspace_profile_preflight_blockers`, `retained_work_recoveries`,
  `assignment_execution_bindings`, `assignment_context_bootstrap`,
  `assignment_authorization_audits`, `assignment_sessions`, `assignment_nudges`,
  `assignment_prompt_intents`, `task_progress`, `task_progress_resets`,
  `task_retry_counts`, `task_unchanged_results`, `task_stacks`,
  `task_base_commits`, `builds_on_dependencies`, `ordering_only_dependencies`,
  `record_attempts`, `record_work`, `record_work_invalidations`,
  `check_activities`, `assignment_check_attempts`, `dispatch_holds`,
  `project_check_templates` and `project_check_template_changes`.
- **Converted into notes:** `check_assessments` (with names from `record_checks`
  and invalidations from `check_invalidations`) become `checks`, one per
  Assessment under its ID; never-assessed Checks are dropped. `record_findings`
  and `finding_activities` become `findings` and a new `finding_activities`, with
  their IDs. Old details become labels. The rules are in
  [Records](../../docs/records.md#notes-from-schema-20). A Finding with no
  state-giving activity is refused by name.
- **Reshaped, every row kept with its ID:** `records` loses `execution_mode`;
  `record_updates` takes the `reopened`, `check-added`, `check-deleted`,
  `finding-raised`, `finding-resolved` and `finding-reopened` kinds and the new
  `message`, `previous_resolution`, `check_id` and `finding_id` columns, empty on
  every old row. Old Updates keep their
  wording, including `execution-mode-changed`. `forced_completions` references
  `record_updates`, so its rows step aside while the table is rebuilt and come
  back unchanged as read-only history. `record_relationships` turns every
  prerequisite link into `waits-for`: Builds-On, legacy and ordering-only links
  were all stored as `depends-on`, told apart only by the dropped marker tables.
  Its index and triggers come back unchanged. Old Updates keep `depends-on`.
- **Kept row for row, with their IDs:** every other table. This includes the
  tables later steps of the same upgrade will reshape, convert or drop.
- **Checks in the transaction**, in order: `PRAGMA integrity_check`,
  `PRAGMA foreign_key_check`, exact equality of every kept table (definition and
  rows), field-by-field equality of what each reshaped table keeps (same rows, IDs
  and values, no new fields on old Updates, every relationship row kept with only
  `depends-on` turned into `waits-for`), exact counts and IDs of the converted
  notes (one Check per Assessment, invalidated exactly where an invalidation was,
  every Finding and Finding activity under its ID and owner), then the result must match schema
  21 exactly and every Record must decode with this version, its Updates, Checks,
  Findings and forced completion included (the error names the row). Any failure
  rolls back the step.

The target advertises no Waits-For decisions (`waits_for_decisions: false`) and
refuses a decisions file. `tests/compare_schema_20_to_21.py OLD NEW` compares the
two files independently of the migration; `cargo test --workspace` runs it on the
synthetic store in `tests/fixtures/schema20_synthetic.sql`.

## Forced completion evidence

Forced completion is gone; `forced_completions` is read-only history that
`record show` still reports. `src/completion.rs` only reads it:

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

These four views describe the core tables. The snapshot and Manual outcome
additions are documented in the appendices below. Boxes without attributes are
references to a table defined in another view, not incomplete definitions.

- Attribute comments beginning with `NULL` mark nullable columns. All other
  attributes are nonnullable in a fresh store (including SQLite integer primary
  keys). Incompatible older schemas are rejected; see below.
- `PK` marks primary-key membership; multiple `PK` attributes form one composite
  key. `FK` marks foreign-key membership. `UK` marks a single-column unique key;
  composite and partial unique indexes are annotated separately.
- Each edge represents a declared foreign key, not an application-level
  association. Crow's-foot notation: `||` = exactly one, `o|` = zero or one,
  `o{` = zero or many. Nullable foreign keys make the referenced entity optional.
- Defaults, enum/check constraints, triggers, and migration details remain in the
  table reference below to keep the diagrams readable.

### 1. Workspaces, Projects, and Records

```mermaid
erDiagram
    workspaces {
        TEXT id PK
        TEXT name
        TEXT root UK
    }
    projects {
        TEXT slug PK
        TEXT registered_folder UK
        TEXT origin_url
        TEXT workspace_id FK "Unique with local_slug"
        TEXT local_slug "Unique with workspace_id"
    }
    records {
        INTEGER id PK
        TEXT record_type
        TEXT workspace_id FK
        TEXT body
        TEXT status
        TEXT completion_resolution "NULL"
    }
    record_projects {
        INTEGER record_id PK,FK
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
    projects ||--o{ record_projects : project_slug
    records ||--o{ record_projects : record_id
    records ||--o{ record_relationships : from_id
    records ||--o{ record_relationships : to_id
    records o|--o{ record_relationships : parent_id
    records o|--o| record_relationships : child_id
    records ||--o{ record_updates : record_id
    records o|--o{ record_updates : related_record_id
    records ||--o{ record_comments : record_id
```

### 2. Agent profiles, Assignments, and audits

`workspaces`, `projects`, and `records` are reference-only boxes defined in view 1.
Assignment profile columns are logical references: no FK connects Assignments to
`agent_profiles`.

```mermaid
erDiagram
    agent_profiles {
        TEXT record_type PK
        INTEGER revision PK
        TEXT provider
        TEXT agent_kind
        TEXT model
        TEXT prompt_template
        INTEGER retry_limit
        INTEGER retry_backoff_millis
        INTEGER startup_timeout_millis
        INTEGER unknown_state_grace_millis
        INTEGER acknowledgement_timeout_millis
        INTEGER acknowledgement_timeout_overridden
        TEXT launch_policy_json "NULL"
    }
    agent_assignments {
        TEXT id PK
        INTEGER record_id FK "Unique with attempt_number; unique while open"
        TEXT project_slug FK
        TEXT profile_record_type "Logical profile reference; no FK"
        INTEGER profile_revision "Logical profile reference; no FK"
        INTEGER attempt_number "Unique with record_id"
        INTEGER claimed_at_millis
        TEXT state
        INTEGER state_changed_at_millis
        INTEGER next_retry_at_millis
        INTEGER retry_count
        INTEGER closed_at_millis "NULL"
        TEXT closure_reason "NULL"
        INTEGER launch_started_at_millis "NULL"
        INTEGER acknowledgement_deadline_millis "NULL"
        INTEGER safe_dispatch_generation
        INTEGER acknowledged_at_millis "NULL"
        TEXT workspace_id FK "NULL; populated by trigger"
        TEXT dispatch_workspace_id "NULL; provider identity; no FK"
    }
    agent_assignment_resources {
        TEXT assignment_id PK,FK
        TEXT resource_kind PK
        TEXT resource_id PK
        INTEGER created_at_millis
        INTEGER retired_at_millis "NULL"
    }
    assignment_unknown_resource_resolutions {
        TEXT assignment_id PK,FK
        INTEGER confirmed_at_millis
        TEXT authority
        TEXT confirmation
    }

    workspaces o|--o{ agent_assignments : workspace_id
    projects ||--o{ agent_assignments : project_slug
    records ||--o{ agent_assignments : record_id
    agent_assignments ||--o{ agent_assignment_resources : assignment_id
    agent_assignments ||--o| assignment_unknown_resource_resolutions : assignment_id
```

### 3. Dispatch configuration and worktrees

`workspaces`, `projects`, and `records` refer to view 1; `agent_profiles` refers
to view 2. Profile-selection edges each represent a **composite** FK.
Generation verification and provider identities have no FK edges.

```mermaid
erDiagram
    project_managed_worktree_configuration {
        TEXT project_slug PK,FK
        TEXT setup_hook
    }
    worktree_claims {
        INTEGER record_id PK,FK
        TEXT project_slug FK
        TEXT path UK
        TEXT state
    }
    workspace_dispatch_configuration {
        TEXT workspace_id PK,FK
        TEXT task_profile_type FK "Composite FK with task_profile_revision"
        INTEGER task_profile_revision FK "NULL"
        TEXT grilling_profile_type FK "Composite FK with grilling_profile_revision"
        INTEGER grilling_profile_revision FK "NULL"
        TEXT herdr_workspace_id UK "NULL; provider identity"
        INTEGER verified_generation "NULL; logical generation reference; no FK"
    }

    projects ||--o| project_managed_worktree_configuration : project_slug
    projects ||--o{ worktree_claims : project_slug
    records ||--o| worktree_claims : record_id
    workspaces ||--o| workspace_dispatch_configuration : workspace_id
    agent_profiles o|--o{ workspace_dispatch_configuration : task_profile
    agent_profiles o|--o{ workspace_dispatch_configuration : grilling_profile
```

### 4. Checks and Findings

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
| `id` | TEXT, PK |
| `name` | TEXT, trimmed value must not be empty |
| `root` | TEXT, UNIQUE |

Triggers prevent updates to `id` or `root`. Canonical filesystem boundaries are
validated by application code, not by SQLite.

### `projects`

| Column | Type / constraint |
| --- | --- |
| `slug` | TEXT, PK; immutable persistence reference |
| `registered_folder` | TEXT, UNIQUE; canonical main checkout root |
| `origin_url` | TEXT |
| `workspace_id` | TEXT, FK → `workspaces.id`, ON DELETE RESTRICT |
| `local_slug` | TEXT; operator-facing Workspace-local slug |

`workspace_project_slugs` uniquely indexes `(workspace_id, local_slug)`.
Despite its name, `projects.slug` is the persistence identity referenced by all
`project_slug` columns; it is not necessarily the local slug. Operator routing
uses Workspace plus `local_slug`.

Triggers require ownership and a nonblank local slug on insert, and prohibit
updates to `slug`, `registered_folder`, `workspace_id`, or `local_slug`.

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

`workspace_records` indexes `(workspace_id, id)`. Triggers require ownership on
insert and prevent Workspace changes. Type applicability, lifecycle rules,
and completion semantics are enforced by repository/application code.

### `record_projects`

- `record_id INTEGER`, FK → `records.id`.
- `project_slug TEXT`, FK → `projects.slug`.
- Composite PK: `(record_id, project_slug)`.

Represents a Record's Project scope, including multi-Project Records. A Record
with no rows here still belongs to a Workspace. An insert trigger rejects
cross-Workspace scope; an update trigger rejects all updates to these rows.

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
| `kind` | TEXT: `created`, `body-edited`, `status-transition`, `relationship-added`, `relationship-removed`, `comment-added`, `comment-deleted`, `check-assessed`, `check-invalidated`, `finding-activity` and `execution-mode-changed` (history only), `reopened`, `check-added`, `check-deleted`, `finding-raised`, `finding-resolved`, `finding-reopened` |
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

Stores durable update history. Each Check and Finding write and its Update are
written in the same transaction; a `check-deleted` Update keeps only the ID. A comment reference can survive deletion of the
comment itself. Status fields have no SQL enum check.

### `record_comments`

- `id INTEGER`, PK.
- `record_id INTEGER`, FK → `records.id`.
- `created_at_millis INTEGER`.
- `author TEXT?`.
- `body TEXT`.

## Checks and Findings

Optional notes on any Record. DDL: [`src/schema/notes.sql`](src/schema/notes.sql),
shared by fresh stores and the 20 → 21 step.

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

## Agent profiles and Assignments

### `agent_profiles`

Composite PK: `(record_type, revision)`.

| Column | Type / constraint |
| --- | --- |
| `record_type` | TEXT: `spec`, `task`, `grilling` |
| `revision` | INTEGER, greater than zero |
| `provider`, `agent_kind`, `model`, `prompt_template` | TEXT |
| `retry_limit`, `retry_backoff_millis` | INTEGER |
| `startup_timeout_millis`, `unknown_state_grace_millis` | INTEGER |
| `acknowledgement_timeout_millis` | INTEGER, default `300000` |
| `acknowledgement_timeout_overridden` | INTEGER, default `0` |
| `launch_policy_json` | TEXT? |

Initialization inserts revision 1 for Spec, Task, and Grilling if missing.
Selections live in Workspace dispatch configuration rather than in a global
"current revision" column. Policy validation and revision immutability are
handled by repository/application code.

### `agent_assignments`

| Column | Type / constraint |
| --- | --- |
| `id` | TEXT, PK |
| `record_id` | INTEGER, FK → `records.id` |
| `project_slug` | TEXT, FK → `projects.slug` |
| `profile_record_type` | TEXT; logical reference to profile type |
| `profile_revision` | INTEGER; logical reference to profile revision |
| `attempt_number`, `claimed_at_millis` | INTEGER |
| `state` | TEXT: `provisioning`, `working`, `idle`, `blocked`, `unknown`; default `provisioning` |
| `state_changed_at_millis`, `next_retry_at_millis`, `retry_count` | INTEGER, default `0` |
| `closed_at_millis` | INTEGER? |
| `closure_reason` | TEXT?: `lost`, `crashed`, `retired`, `replaced` |
| `launch_started_at_millis`, `acknowledgement_deadline_millis`, `acknowledged_at_millis` | INTEGER? |
| `safe_dispatch_generation` | INTEGER, default `0` |
| `workspace_id` | TEXT?, FK → `workspaces.id`, ON DELETE RESTRICT |
| `dispatch_workspace_id` | TEXT?; captured provider Workspace identity, no FK |

`(record_id, attempt_number)` is UNIQUE. The partial unique index
`one_open_agent_assignment_per_record` on `record_id` where
`closed_at_millis IS NULL` prevents concurrent open attempts for a Record.

An AFTER INSERT trigger captures `workspace_id` from the Record and
`dispatch_workspace_id` from its Workspace dispatch configuration. Another
trigger prevents updates to either binding once the old `workspace_id` is
nonnull. The nullable schema supports that initial trigger population.
There is no composite FK to `agent_profiles`.

### Assignment supporting tables

| Table | Columns and keys | Purpose |
| --- | --- | --- |
| `agent_assignment_resources` | `assignment_id TEXT` FK → `agent_assignments.id`, `resource_kind TEXT`, `resource_id TEXT`, `created_at_millis INTEGER`, `retired_at_millis INTEGER?`; PK `(assignment_id, resource_kind, resource_id)` | Tracks resources and retained cleanup evidence |
| `assignment_unknown_resource_resolutions` | `assignment_id TEXT` PK/FK → `agent_assignments.id`, `confirmed_at_millis INTEGER`, `authority TEXT`, `confirmation TEXT` | Explicit resolution evidence for unknown resources |

## Managed worktrees and dispatch controls

| Table | Columns and keys |
| --- | --- |
| `project_managed_worktree_configuration` | `project_slug TEXT` PK/FK → `projects.slug`, `setup_hook TEXT` |
| `worktree_claims` | `record_id INTEGER` PK/FK → `records.id`, `project_slug TEXT` FK → `projects.slug`, `path TEXT UNIQUE`, `state TEXT` in `reserving`, `active`, `cleanup-required` |

`worktree_claims_requiring_cleanup` indexes `state` only where
`state = 'cleanup-required'`. Single-Project Task eligibility, and worktree retention
are repository/application rules.

### `workspace_dispatch_configuration`

| Column | Type / constraint |
| --- | --- |
| `workspace_id` | TEXT, PK/FK → `workspaces.id`, ON DELETE CASCADE |
| `task_profile_type` | TEXT, fixed to `task`, default `task` |
| `task_profile_revision` | INTEGER?, greater than zero |
| `grilling_profile_type` | TEXT, fixed to `grilling`, default `grilling` |
| `grilling_profile_revision` | INTEGER?, greater than zero |
| `herdr_workspace_id` | TEXT?, UNIQUE, nonblank when present |
| `verified_generation` | INTEGER?, nonnegative |

Composite FKs `(task_profile_type, task_profile_revision)` and
`(grilling_profile_type, grilling_profile_revision)` reference
`agent_profiles(record_type, revision)`. Null revisions allow incomplete setup.
The unique provider Workspace identity prevents two Forge Workspaces from sharing
one binding in the same store.

## Initialization and compatibility

Opening a repository first checks SQLite's `application_id` and `user_version`
inside an immediate transaction, before any schema or data initialization.
An empty, unmarked database can be initialized. An existing database must carry
Forge's application marker and the current schema revision. Unversioned,
foreign, or differently versioned stores fail with `fresh-store-required`
without conversion, deletion, reset, or initialization writes.

Initialization and compatibility stamping commit together. Concurrent first
opens serialize through SQLite's write lock. Ordinary restart retains existing
Records, history, Assignments, resources, and safety state.

The initialization helpers still build the current schema in this order:
base tables → Check and Finding note tables → Record/relationship/update
initialization → Assignment, profile, audit, and worktree initialization →
Workspace ownership → Record ownership → Workspace dispatch
configuration and binding triggers. They are not an upgrade path for incompatible
stores. Every subsequent breaking storage-contract change must advance the
schema revision in `src/schema_compatibility.rs` and extend the offline upgrade
(see [Upgrading from schema 20](#upgrading-from-schema-20)).

Select a fresh store rather than inventing ownership or rewriting version markers.
Any local reset is a separate operator action: first safely retire ownership and
reconcile retained resources. Opening a store never performs that reset.

## Inspecting an existing database safely

Use a read-only connection; do not run the repository initializer just to inspect
an existing store:

```sh
sqlite3 -readonly /path/to/forge.sqlite3 '.schema'
sqlite3 -readonly /path/to/forge.sqlite3 'PRAGMA table_info(agent_assignments);'
sqlite3 -readonly /path/to/forge.sqlite3 'PRAGMA foreign_key_list(agent_assignments);'
sqlite3 -readonly /path/to/forge.sqlite3 'PRAGMA index_list(record_relationships);'
```

See [Development](../../docs/development.md) and
[Forgeup locations](../docs/forgeup.md#locations-and-recovery) for database location
and revision-specific storage details.
