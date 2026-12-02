"""Compare a schema 20 store with its schema 21 upgrade, independently of the migration.

Usage: python3 tests/compare_schema_20_to_21.py OLD.db NEW.db

Opens both files read-only and checks what the 20 to 21 step keeps. It shares no
code with the migration: the table lists below are written from the spec, not
read from the store crate. Exits 1 and lists every difference on failure.

`cargo test --workspace` runs it on the synthetic store
(crates/store/tests/storage_upgrades.rs).
"""
import json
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
    "record_updates": {
        "dropped": [],
        "added": ["message", "previous_resolution", "check_id", "finding_id"],
    },
}

# Every prerequisite link becomes Waits-For: schema 20 stored Builds-On, legacy and
# ordering-only links all as depends-on, told apart only by the dropped marker
# tables. Every other row is kept as it was.
RELATIONSHIPS = "record_relationships"
PREREQUISITE_BEFORE, PREREQUISITE_AFTER = "depends-on", "waits-for"

# Tables later steps drop. Until then the step keeps them exactly as they were.
NOT_YET_HANDLED = {
    "agent_profiles",
    "workspace_dispatch_configuration",
    "agent_assignments",
    "agent_assignment_resources",
    "assignment_unknown_resource_resolutions",
}

# Converted into the Check and Finding notes. Only finding_activities keeps its name.
CONVERTED = {
    "check_assessments",
    "record_checks",
    "check_invalidations",
    "record_findings",
    "finding_activities",
}
NOTES = {"checks", "findings", "finding_activities"}

DROPPED = {
    "agent_dispatch_configuration",
    "assignment_authorization_audits",
    "assignment_check_attempts",
    "assignment_context_bootstrap",
    "assignment_execution_bindings",
    "assignment_nudges",
    "assignment_prompt_intents",
    "assignment_sessions",
    "builds_on_dependencies",
    "check_activities",
    "dispatch_holds",
    "dispatch_provider_generation",
    "ordering_only_dependencies",
    "project_agent_dispatch_configuration",
    "project_check_template_changes",
    "project_check_templates",
    "record_attempts",
    "record_work",
    "record_work_invalidations",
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


def labels(*pairs):
    return [{"name": name, "value": value} for name, value in pairs if value is not None]


def other_assignment(assignment, actor):
    return assignment if assignment is not None and assignment != actor else None


def evidence_commit(evidence, revision):
    try:
        commit = json.loads(evidence).get("commit")
    except (ValueError, AttributeError):
        commit = None
    return commit if commit is not None else revision


def expected_checks(old):
    invalidations = {
        row[0]: row[1:]
        for row in old.execute(
            "SELECT assessment_id, actor, message, created_at_millis FROM check_invalidations"
        )
    }
    names = {
        row[0]: row[1:] for row in old.execute("SELECT id, record_id, name FROM record_checks")
    }
    expected = {}
    for (id_, check, verdict, actor, message, created, revision, assignment, evidence) in old.execute(
        "SELECT id, check_id, verdict, actor, message, created_at_millis, revision, assignment_id, evidence_json FROM check_assessments"
    ):
        record, name = names[check]
        invalidation = invalidations.get(id_)
        by, why, when = invalidation if invalidation else (None, None, None)
        expected[id_] = (
            record, name, verdict, message, actor, created,
            labels(
                ("commit", evidence_commit(evidence, revision)),
                ("assignment", other_assignment(assignment, actor)),
                ("invalidated-by", by),
                ("invalidation", why),
                ("invalidated-at", None if when is None else str(when)),
            ),
            int(invalidation is not None), 1,
        )
    return expected


STATE_ACTIONS = {
    "raise": ("open", "open"),
    "reopen": ("open", "open"),
    "respond": ("open", "awaiting-review"),
    "resolve": ("resolved", "resolved"),
    "dismiss": ("resolved", "dismissed"),
}
NEW_ACTIONS = {"raise": "raise", "resolve": "resolve", "dismiss": "resolve", "reopen": "reopen"}


def expected_findings(old):
    latest = {}
    for finding, action in old.execute(
        "SELECT finding_id, action FROM finding_activities ORDER BY id"
    ):
        if action in STATE_ACTIONS:
            latest[finding] = STATE_ACTIONS[action]
    return {
        id_: (
            record, latest[id_][0],
            labels(
                ("severity", severity),
                ("blocking", "true" if blocking else "false"),
                ("state", latest[id_][1]),
            ),
            1,
        )
        for id_, record, severity, blocking in old.execute(
            "SELECT id, record_id, severity, blocking FROM record_findings"
        )
    }


def expected_activities(old):
    return {
        id_: (
            finding, NEW_ACTIONS.get(action, "note"), message, actor, created,
            labels(
                ("action", None if action in ("raise", "resolve", "reopen", "note") else action),
                ("response", response),
                ("amendment", amendment),
                ("commit", revision),
                ("assignment", other_assignment(assignment, actor)),
            ),
        )
        for (id_, finding, action, actor, assignment, response, amendment, message, revision, created) in old.execute(
            "SELECT id, finding_id, action, actor, assignment_id, response, amendment, message, revision, created_at_millis FROM finding_activities"
        )
    }


def actual(new, sql):
    found = {}
    for row in new.execute(sql):
        values = list(row[1:])
        values = [json.loads(v) if isinstance(v, str) and v.startswith("[") else v for v in values]
        found[row[0]] = tuple(values)
    return found


def compare_notes(old, new):
    problems = []
    for table, expected, sql in (
        (
            "checks",
            expected_checks(old),
            "SELECT id, record_id, name, verdict, message, author, created_at_millis, labels, invalidated, migrated FROM checks",
        ),
        (
            "findings",
            expected_findings(old),
            "SELECT id, record_id, state, labels, migrated FROM findings",
        ),
        (
            "finding_activities",
            expected_activities(old),
            "SELECT id, finding_id, action, message, author, created_at_millis, labels FROM finding_activities",
        ),
    ):
        found = actual(new, sql)
        if set(found) != set(expected):
            problems.append(
                f"{table} IDs differ: missing {sorted(set(expected) - set(found))}, "
                f"unexpected {sorted(set(found) - set(expected))}"
            )
        for id_ in sorted(set(found) & set(expected)):
            if found[id_] != expected[id_]:
                problems.append(f"{table} row {id_} is {found[id_]}, expected {expected[id_]}")
    return problems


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
    expected_old = (
        UNCHANGED | set(RESHAPED) | {RELATIONSHIPS} | NOT_YET_HANDLED | CONVERTED | DROPPED
    )
    if old_tables != expected_old:
        problems.append(
            f"old store tables differ from schema 20: missing {sorted(expected_old - old_tables)}, "
            f"unexpected {sorted(old_tables - expected_old)}"
        )
    for table in sorted(DROPPED & new_tables):
        problems.append(f"{table} should be dropped")
    for table in sorted(new_tables - old_tables - NOTES):
        problems.append(f"{table} is new")
    for table in sorted((CONVERTED - NOTES) & new_tables):
        problems.append(f"{table} should be converted and gone")
    if NOTES <= new_tables and CONVERTED <= old_tables:
        problems.extend(compare_notes(old, new))
    else:
        problems.append(f"note tables missing: {sorted(NOTES - new_tables)}")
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
