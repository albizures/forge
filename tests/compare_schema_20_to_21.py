"""Compare a schema 20 store with its schema 21 upgrade, independently of the migration.

Usage: python3 tests/compare_schema_20_to_21.py OLD.db NEW.db

Opens both files read-only and checks what the 20 to 21 step keeps. It shares no
code with the migration: the table lists below are written from the spec, not
read from the store crate. Exits 1 and lists every difference on failure.

`cargo test --workspace` runs it on the synthetic store
(crates/store/tests/storage_upgrades.rs).
"""
import sqlite3
import sys
from collections import Counter
from pathlib import Path

APPLICATION_ID = 0x464F5247

# Kept with their rows and IDs exactly as they were.
UNCHANGED = {
    "workspaces",
    "projects",
    "record_projects",
    "record_comments",
    "worktree_claims",
    "project_managed_worktree_configuration",
    "forced_completions",
}

# Reshaped: every row keeps its ID and every field it had, except the columns
# dropped; columns added are empty on every old row.
RESHAPED = {
    "records": {"dropped": ["execution_mode"], "added": []},
    "record_updates": {"dropped": [], "added": ["message", "previous_resolution"]},
}

# Every prerequisite link becomes Waits-For: schema 20 stored Builds-On, legacy and
# ordering-only links all as depends-on, told apart only by the dropped marker
# tables. Every other row is kept as it was.
RELATIONSHIPS = "record_relationships"
PREREQUISITE_BEFORE, PREREQUISITE_AFTER = "depends-on", "waits-for"

# Tables later steps reshape, convert or drop. Until then the step keeps them
# exactly as they were.
NOT_YET_HANDLED = {
    # Converted into Checks and Findings.
    "check_assessments",
    "record_checks",
    "check_invalidations",
    "record_findings",
    "finding_activities",
    # Dropped once nothing reads them.
    "agent_profiles",
    "workspace_dispatch_configuration",
    "dispatch_holds",
    "agent_assignments",
    "agent_assignment_resources",
    "assignment_unknown_resource_resolutions",
    "assignment_check_attempts",
    "project_check_templates",
    "project_check_template_changes",
    "record_attempts",
    "record_work",
    "record_work_invalidations",
    "check_activities",
}

DROPPED = {
    "agent_dispatch_configuration",
    "assignment_authorization_audits",
    "assignment_context_bootstrap",
    "assignment_execution_bindings",
    "assignment_nudges",
    "assignment_prompt_intents",
    "assignment_sessions",
    "builds_on_dependencies",
    "dispatch_provider_generation",
    "ordering_only_dependencies",
    "project_agent_dispatch_configuration",
    "retained_work_recoveries",
    "task_base_commits",
    "task_progress",
    "task_progress_resets",
    "task_retry_counts",
    "task_stacks",
    "task_unchanged_results",
    "workspace_profile_preflight_blockers",
}


def open_read_only(path):
    return sqlite3.connect(Path(path).resolve().as_uri() + "?mode=ro", uri=True)


def pragma(connection, name):
    return connection.execute(f"PRAGMA {name}").fetchone()[0]


def tables(connection):
    return {
        name
        for (name,) in connection.execute(
            "SELECT name FROM sqlite_schema WHERE type = 'table' AND name NOT LIKE 'sqlite_%'"
        )
    }


def columns(connection, table):
    return [row[1] for row in connection.execute(f'PRAGMA table_info("{table}")')]


def rows(connection, table, selected="*"):
    return Counter(connection.execute(f'SELECT {selected} FROM "{table}"').fetchall())


def compare_reshaped(old, new, table, change):
    problems = []
    old_columns, new_columns = columns(old, table), columns(new, table)
    kept = [c for c in old_columns if c not in change["dropped"]]
    if new_columns != kept + change["added"]:
        return [f"{table} columns are {new_columns}, expected {kept + change['added']}"]
    selected = ", ".join(f'"{c}"' for c in kept)
    before, after = rows(old, table, selected), rows(new, table, selected)
    if before != after:
        problems.append(
            f"{table} kept fields differ: {sum((before - after).values())} lost, "
            f"{sum((after - before).values())} added"
        )
    for column in change["added"]:
        (filled,) = new.execute(
            f'SELECT count(*) FROM "{table}" WHERE "{column}" IS NOT NULL'
        ).fetchone()
        if filled:
            problems.append(f"{table}.{column} is set on {filled} old rows")
    return problems


def compare_relationships(old, new):
    if columns(old, RELATIONSHIPS) != columns(new, RELATIONSHIPS):
        return [f"{RELATIONSHIPS} columns changed"]
    expected = Counter()
    for row, count in rows(old, RELATIONSHIPS, "from_id, to_id, parent_id, child_id, kind").items():
        kind = PREREQUISITE_AFTER if row[4] == PREREQUISITE_BEFORE else row[4]
        expected[row[:4] + (kind,)] += count
    after = rows(new, RELATIONSHIPS, "from_id, to_id, parent_id, child_id, kind")
    if expected != after:
        return [
            f"{RELATIONSHIPS} rows differ: {sum((expected - after).values())} lost, "
            f"{sum((after - expected).values())} added"
        ]
    return []


def compare(old, new):
    problems = []
    if pragma(old, "user_version") != 20:
        problems.append(f"old store is schema {pragma(old, 'user_version')}, not 20")
    if pragma(new, "user_version") != 21:
        problems.append(f"new store is schema {pragma(new, 'user_version')}, not 21")
    for connection, label in ((old, "old"), (new, "new")):
        if pragma(connection, "application_id") != APPLICATION_ID:
            problems.append(f"{label} store is not a Forge store")
    old_tables, new_tables = tables(old), tables(new)
    expected_old = UNCHANGED | set(RESHAPED) | {RELATIONSHIPS} | NOT_YET_HANDLED | DROPPED
    if old_tables != expected_old:
        problems.append(
            f"old store tables differ from schema 20: missing {sorted(expected_old - old_tables)}, "
            f"unexpected {sorted(old_tables - expected_old)}"
        )
    for table in sorted(DROPPED & new_tables):
        problems.append(f"{table} should be dropped")
    for table in sorted(new_tables - old_tables):
        problems.append(f"{table} is new")
    for table in sorted(set(RESHAPED) & old_tables):
        if table not in new_tables:
            problems.append(f"{table} is missing")
            continue
        problems.extend(compare_reshaped(old, new, table, RESHAPED[table]))
    if RELATIONSHIPS in old_tables:
        if RELATIONSHIPS in new_tables:
            problems.extend(compare_relationships(old, new))
        else:
            problems.append(f"{RELATIONSHIPS} is missing")
    for table in sorted((UNCHANGED | NOT_YET_HANDLED) & old_tables):
        if table not in new_tables:
            problems.append(f"{table} is missing")
            continue
        if columns(old, table) != columns(new, table):
            problems.append(f"{table} columns changed")
            continue
        before, after = rows(old, table), rows(new, table)
        if before != after:
            problems.append(
                f"{table} rows differ: {sum((before - after).values())} lost, "
                f"{sum((after - before).values())} added"
            )
    return problems


def main(argv):
    if len(argv) != 3:
        print(__doc__.strip().splitlines()[2], file=sys.stderr)
        return 2
    old, new = open_read_only(argv[1]), open_read_only(argv[2])
    try:
        problems = compare(old, new)
    finally:
        old.close()
        new.close()
    for problem in problems:
        print(problem)
    if problems:
        return 1
    print("schema 20 to 21: everything kept is equal")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
