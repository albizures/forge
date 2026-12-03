# Revision State upgrades

Forgeup can explicitly carry a database from one registered Forge Revision into
another. It preserves the source database and upgrades a consistent copy. Ordinary
repository opening still rejects incompatible schemas before initialization writes;
it never migrates, resets, or rewrites an older store's marker.

Supported transfers target schema **21** from schema **20**, plus same-schema
transfers of schema 21. A store at schema 19 or older is refused with a pointer to
Forge's Stop revision (`56cd147`): upgrade it to schema 20 there first. Newer,
foreign, corrupt and structurally inconsistent stores are rejected. A same-schema
application update still needs state transfer because Revision State is isolated.

## The 20 to 21 step

Schema 21 is the tracker. The one step, run in a single transaction on a copy:

- **Keeps** every Record with its ID, Body, status and Completion Resolution, and
  every Comment, Relationship, Update, Worktree Claim (in any state) and Setup
  Hook. Past forced completions stay as read-only history.
- **Reshapes** three tables, keeping every row: `records` loses its Execution
  Mode; `record_updates` accepts the reopen and note kinds and keeps old wording;
  `record_relationships` turns every prerequisite link (Builds-On, legacy or
  ordering-only) into `waits-for`.
- **Converts** past Assessments into Checks and past Findings into Findings,
  under their IDs. See [notes from schema 20](records.md#notes-from-schema-20).
- **Drops** the 32 tables that only served autonomy, listed below.
- **Refuses** only an open Assignment, an unretired Assignment resource or a live
  dispatch scan lease, naming the rows, plus any row this version cannot decode or
  that breaks a foreign key. Open attempts, holds, unfinished Tasks and claims in
  `reserving` or `cleanup-required` never refuse.

It writes no Comments or Updates and converts no PR links. Integrity, foreign
keys, the kept, reshaped and converted rows and the exact schema 21 contract are
checked inside the transaction; any failure rolls back everything. The
[store README](../crates/store/README.md#upgrading-from-schema-20) lists the
tables and every check.

## Dropped data and where it lives

Schema 21 has no copy of these tables, and no Forge command reads them. Their rows
stay in the schema 20 database: the source Revision State, which upgrading never
modifies, the prepared snapshot `state/<target>/upgrades/<id>/source.db` until
`upgrade cleanup`, and any archive you keep.

| Data | Schema 20 tables | What schema 21 keeps |
| --- | --- | --- |
| Dispatch configuration and scans | `agent_dispatch_configuration`, `dispatch_provider_generation`, `project_agent_dispatch_configuration`, `workspace_dispatch_configuration`, `workspace_profile_preflight_blockers` | Nothing |
| Agent Profiles | `agent_profiles` | Nothing |
| Assignments, sessions and their resources | `agent_assignments`, `agent_assignment_resources`, `assignment_unknown_resource_resolutions`, `assignment_execution_bindings`, `assignment_context_bootstrap`, `assignment_authorization_audits`, `assignment_sessions`, `assignment_prompt_intents`, `retained_work_recoveries` | Comments and Updates the Assignments wrote |
| Nudges | `assignment_nudges` | Nothing |
| Holds, progress and retry counts | `dispatch_holds`, `task_progress`, `task_progress_resets`, `task_retry_counts` | Record status |
| Stacks and ordering markers | `task_stacks`, `task_unchanged_results`, `task_base_commits`, `builds_on_dependencies`, `ordering_only_dependencies` | Each link, as Waits-For |
| Attempts and evidence | `record_attempts`, `record_work`, `record_work_invalidations`, `assignment_check_attempts`, `check_activities` | Assessments, as Checks with their commit as a label |
| Check Templates | `project_check_templates`, `project_check_template_changes` | Nothing |

### Read the archive

Keep the prepared snapshot before cleanup, for example as
`~/.local/share/forge-archive/schema-20/source.db`, read-only, with its SHA-256 and
the source revision beside it. Check it, then open it read-only so that SQLite
never writes to it:

```sh
sha256sum -c ~/.local/share/forge-archive/schema-20/source.db.sha256
sqlite3 -readonly ~/.local/share/forge-archive/schema-20/source.db '.tables'
sqlite3 'file:/home/me/.local/share/forge-archive/schema-20/source.db?mode=ro' \
  'SELECT id, record_id, closed_at_millis FROM agent_assignments ORDER BY id;'
```

Never open the archive with a Forge daemon or the repository initializer: it is a
schema 20 store, and this version refuses it.

## Preconditions

- Both revisions must be registered, distinct, and have valid immutable artifacts.
- The current target implements offline upgrade interface 2. Updated Forgeup also
  accepts interface-1 targets without decision input and retains interface-1 receipt
  recovery. A source need not implement either interface, but its schema must be
  supported. Install the matching updated Forgeup first; older managers cannot
  interpret interface 2.
- Stop both daemons. Exclusively acquire their existing `.lock` sidecars before
  execution. A live or ambiguous managed runtime record remains a blocker even if
  its database lock is available. Direct SQLite writers and deliberate manager
  bypasses remain outside the advisory-lock boundary.
- From schema 20, close open Assignments, retire their resources and let any
  dispatch scan lease expire, using the source revision; the step refuses them.
  Worktree Claims in any state come through unchanged.
- `--confirm-agents-stopped` is the operator's explicit assertion that no agent
  from the old revision can still write. Nothing is shut down or cleaned up.
- The destination must be zero-length or exactly pristine initialized state. No merge or implicit overwrite is supported. Destination
  SQLite WAL/journal sidecars block publication; checkpoint and close them through
  their owner rather than deleting them.

## Plan, prepare, activate

Replace `old` and `new` with registered selectors or aliases:

```sh
forgeup upgrade plan --from old --to new
forgeup upgrade prepare --from old --to new --confirm-agents-stopped
forgeup upgrade status --to new
forgeup upgrade activate --to new --confirm-agents-stopped
forgeup daemon start
forge status
```

Upgrade commands emit structured JSON on stdout and diagnostics on stderr. A plan
is read-only, reports the schema steps, preservation evidence, and blockers, and
makes no reservation. Unsupported schemas or invalid contracts are errors rather
than eligible plans. Execution rechecks all mutable prerequisites under the global
registry lock and both database ownership locks.

Preparation snapshots committed SQLite state, including WAL data, into private
`state/<target>/upgrades/<id>/source.db`. The target's storage code applies the
20 to 21 step in one transaction to a unique `staging-<nonce>.db`. A schema marker advances
only inside that transaction. Validation covers SQLite integrity, foreign keys, the exact schema 21
table/index/trigger contract, Record decoding, exact preservation of every kept
table, field-by-field preservation of every reshaped one, and exact counts and IDs
of the converted notes. Nothing is fabricated.

The inventory hashes each typed stored value, independently of row order and page
layout, and includes row counts and schema definitions. It is not a substitute for
migration-specific domain tests. Update history keeps its original dependency
terminology.

Only a validated, synced staging artifact is atomically published over a pristine
destination. The receipt retains both Revision Identities, executable hashes,
source/destination inventories, migration steps, validation results, and progress.
No runtime process record or log is adopted as live target state. Registered paths,
IDs, relationships and history are retained; filesystem relocation, worktree
repair, and external-resource cleanup are not part of upgrading.

Preparation never selects or starts a revision. Ordinary `forgeup use new` and
managed startup refuse an unactivated target. Activation checks destination validity
and source freshness under ownership locks, then selects without starting a daemon.
If the source changed, either explicitly archive the unactivated copy and prepare
again, or deliberately accept the older snapshot:

```sh
forgeup upgrade discard --to new
forgeup upgrade prepare --from old --to new --confirm-agents-stopped
```

Alternatively, `forgeup upgrade activate --to new --confirm-agents-stopped
--accept-stale-source` records acceptance that intervening source work is omitted.
This never merges that work. `discard` accepts only an unchanged, unactivated
publication, archives it as `prepared.db`, and resets the destination to empty. It
refuses changed/user-written destinations and activated upgrades.

## Waits-For decisions

Offline interface 2 lets a target advertise `waits_for_decisions` and accept an
optional decisions file (`forgeup upgrade prepare --waits-for-decisions FILE`).
The current target advertises `waits_for_decisions: false`: Forgeup refuses a
non-empty decisions file before migrating, and the target refuses one too. This
interface revision is separate from the storage schema and the unchanged daemon
Management Protocol revision 1.

## Recovery and retries

The journal is `state/<target>/upgrade.json`. Stages are `preparing`,
`ready-to-publish`, `prepared`, `activating`, `activated`, and `discarding`.

- Exact preparation retries retain the original receipt and snapshot. Conflicting
  source/target artifacts or state fail rather than silently starting over.
- During preparation, the snapshot is published only after its working database
  is closed and validated. An incomplete snapshot reservation requires recovery.
  Each migration attempt uses a new staging pathname, retaining interrupted ones.
  A worker surviving a killed manager can finish only into its own old artifact;
  it cannot overwrite the retry's staging file or publication. The retained
  snapshot is revalidated before migrations run on a fresh copy.
- Before publication, durable intent records the validated target fingerprint.
  After a crash, publication is recognized by the destination matching that
  fingerprint; the migration is not rerun against the destination.
- `forgeup upgrade recover --to new` can recognize completed publication or archive
  an unpublished attempt as `abandoned.json`, retaining snapshot/staging evidence.
  Corrupt or ambiguous data is not treated as successful publication.
- Once activation begins, retry `upgrade activate`. The `activating` journal blocks
  daemon startup until registry selection and receipt progress are reconciled.
- Interrupted `discard` can be completed with `upgrade recover` or `upgrade discard`;
  the validated prepared archive must remain available before resetting state.
- Guards are scanned from retained Revision State, not just installed executables.
  Replacing/removing a revision participating in a retained receipt is refused,
  preventing accidental loss of recovery provenance. Such revisions must remain
  registered in this initial implementation; lineage-retirement administration is
  deliberately not provided.

Snapshots remain until explicit cleanup:

```sh
forgeup upgrade cleanup --to new
```

Cleanup after activation deletes only that receipt's known backup/staging files.
It does not delete the source database, receipt, lineage guards, interrupted
workers' older staging files, or abandoned attempt archives. Those artifacts remain
available for separate operator retention; establish that workers cannot still
write them before any external cleanup.
Do not hand-edit receipts or SQLite schema markers to bypass recovery.

## Rollback is limited

Before activation, `forgeup upgrade discard --to new` abandons the prepared copy;
the source revision is still selected and nothing was lost.

After activation, the only way back is Stop's revision (`56cd147`), which holds the
data as of the switch. Every write made on schema 21 is lost there: there is no
reverse migration, no loading of dropped data back, and no merge. Earlier
revisions are excluded because they restart the loop. Stop the new daemon and
confirm it is stopped first, so that two stores never both take writes, then:

```sh
forgeup daemon stop
forgeup use old --acknowledge-divergence
forgeup daemon start
```

The acknowledgement is durable. Going forward again needs a newly registered
revision and a fresh `prepare`. Once real work is recorded on schema 21, fix
problems forward instead.

### Older clients

**Manager compatibility fence:** first preparation advances the Forgeup registry
to schema 2. Older Forgeup executables and older Forge CLIs embedding schema-1-only
managed resolution reject that registry. Otherwise an older embedded manager could
silently bypass upgrade reservations and rollback guards. Install the new Forgeup
before using upgrades; retain it for lifecycle and recovery. Registry schema 1
remains readable without automatic modification until an upgrade is prepared.
Abandoning an attempt does not downgrade the registry.

For an older CLI after acknowledged rollback, start its daemon with the updated
Forgeup, find its endpoint using `forgeup list`, and explicitly supply
`--server-url http://HOST:PORT/rpc`. That override bypasses embedded managed
resolution. Do not interpret its availability as permission to bypass lineage
checks. Rollback compatibility must be rehearsed with the actual old binaries; unit tests do not certify every historical version.

## Implementation and verification

- Forgeup owns orchestration and filesystem/process boundaries in
  `crates/forgeup/src/upgrade.rs`.
- Shared offline contracts live in `forge-app::storage_upgrade`; this dependency
  keeps manager/target types consistent without duplicating application SQL.
- Storage conversion and validation live in `crates/store/src/upgrade.rs`, with
  the frozen schema 20 contract and the 20 → 21 step under `src/upgrade/`.
- The target adapter is `forge-server --state-upgrade ...`; it never binds a
  listener. It is an internal manager interface, not a supported standalone manual
  database upgrade command. Callers must enforce daemon ownership separately.
- `sha2` reuses the project's existing hashing dependency for preservation
  inventories. Rusqlite's `backup` feature provides consistent SQLite snapshots;
  copying a live main database file would omit committed WAL data.

Every future incompatible schema change must add a frozen contract, a new step, compatibility advertisement, preservation tests, and failure/recovery
coverage. Never implement a historical migration by calling mutable current-schema
initializers. Storage schema and offline interface versions are separate from the
unchanged daemon Management Protocol revision 1.

Run the normal Rust gates, then build matching release executables and exercise the
real subprocess boundary in a private temporary Forgeup home:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
git diff --check
cargo build --release -p forgeup -p forge-cli -p forge-server
python3 -m unittest discover -s tests -p 'test_state_upgrades.py'
```

The subprocess test defaults to `target/release` (`FORGE_TEST_BIN_DIR` overrides it).
Debug binaries can exceed its command timeout due to hashing large unoptimized
artifacts. It covers a same-schema transfer with real Record/Comment/Update
preservation, managed startup rejection and rollback acknowledgement, and a
schema 20 → 21 upgrade of the synthetic store followed by the comparison script.
Rust tests in `crates/store` cover each refusal, the forced failure of each
in-transaction check, an undecodable Record, WAL snapshots and structural
incompatibility; `crates/forgeup` covers plan, prepare and activate with the real
binaries.
These local tests are not production migration sign-off or cross-platform crash/
power-loss certification. Apply the deployment owner's backup and recovery policy.
