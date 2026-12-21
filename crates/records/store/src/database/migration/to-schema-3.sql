-- Record Types come from a Scheme Version. Every Record is pinned to `default@1`, which the step
-- registers after this SQL, from its frozen JSON. The CHECKs on types and Kinds go, since a Scheme
-- Version decides them. Relationships keep their Behaviour and take their `default@1` names:
-- `parent-child` becomes `child-of` and `initiative` becomes `part-of`.
CREATE TABLE scheme_versions (
    name TEXT NOT NULL,
    version INTEGER NOT NULL CHECK (version >= 1),
    -- UTC, as ISO 8601.
    registered_at TEXT NOT NULL,
    definition TEXT NOT NULL,
    source TEXT,
    PRIMARY KEY (name, version)
);
CREATE TRIGGER scheme_version_immutable
BEFORE UPDATE ON scheme_versions
BEGIN SELECT RAISE(ABORT, 'Scheme Versions are immutable'); END;

CREATE TABLE new_records (
    id INTEGER PRIMARY KEY NOT NULL,
    record_type TEXT NOT NULL,
    scheme_name TEXT NOT NULL,
    scheme_version INTEGER NOT NULL,
    body TEXT NOT NULL,
    status TEXT NOT NULL CHECK (status IN ('open', 'in_progress', 'done')),
    completion_resolution TEXT,
    checkout_machine TEXT CHECK (checkout_machine IS NULL OR trim(checkout_machine) != ''),
    checkout_path TEXT CHECK (checkout_path IS NULL OR checkout_path != ''),
    CHECK ((checkout_machine IS NULL) = (checkout_path IS NULL)),
    FOREIGN KEY (scheme_name, scheme_version) REFERENCES scheme_versions(name, version)
);
INSERT INTO new_records (id, record_type, scheme_name, scheme_version, body, status,
                         completion_resolution, checkout_machine, checkout_path)
    SELECT id, record_type, 'default', 1, body, status, completion_resolution, checkout_machine,
           checkout_path
    FROM records;

CREATE TABLE new_record_relationships (
    from_id INTEGER NOT NULL REFERENCES records(id),
    to_id INTEGER NOT NULL REFERENCES records(id),
    kind TEXT NOT NULL,
    behaviour TEXT NOT NULL CHECK (behaviour IN ('tree', 'prerequisite', 'group', 'origin')),
    PRIMARY KEY (from_id, to_id, kind)
);
-- Schema 2 stored a link from its dependent side already: `from_id` is the child.
INSERT INTO new_record_relationships (from_id, to_id, kind, behaviour)
    SELECT from_id, to_id,
           CASE kind
               WHEN 'parent-child' THEN 'child-of'
               WHEN 'initiative' THEN 'part-of'
               ELSE kind
           END,
           CASE kind
               WHEN 'parent-child' THEN 'tree'
               WHEN 'waits-for' THEN 'prerequisite'
               WHEN 'initiative' THEN 'group'
               WHEN 'generated-by' THEN 'origin'
           END
    FROM record_relationships;

CREATE TABLE new_record_updates (
    id INTEGER PRIMARY KEY NOT NULL,
    record_id INTEGER NOT NULL REFERENCES records(id),
    created_at_millis INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('created', 'body-edited', 'status-transition', 'relationship-added', 'relationship-removed', 'comment-added', 'comment-deleted', 'reopened', 'check-added', 'check-deleted', 'finding-raised', 'finding-resolved', 'finding-reopened', 'checkout')),
    from_status TEXT,
    to_status TEXT,
    related_record_id INTEGER REFERENCES records(id),
    comment_id INTEGER,
    relationship_kind TEXT,
    message TEXT,
    previous_resolution TEXT,
    check_id INTEGER,
    finding_id INTEGER,
    from_machine TEXT,
    from_path TEXT,
    to_machine TEXT,
    to_path TEXT,
    CHECK ((from_machine IS NULL) = (from_path IS NULL)),
    CHECK ((to_machine IS NULL) = (to_path IS NULL)),
    CHECK (kind = 'checkout' OR (from_machine IS NULL AND to_machine IS NULL))
);
-- An entry without a Kind, from before ADR-0004, stays without one.
INSERT INTO new_record_updates (id, record_id, created_at_millis, kind, from_status, to_status,
                                related_record_id, comment_id, relationship_kind, message,
                                previous_resolution, check_id, finding_id, from_machine, from_path,
                                to_machine, to_path)
    SELECT id, record_id, created_at_millis, kind, from_status, to_status, related_record_id,
           comment_id,
           CASE relationship_kind
               WHEN 'parent-child' THEN 'child-of'
               WHEN 'initiative' THEN 'part-of'
               ELSE relationship_kind
           END,
           message, previous_resolution, check_id, finding_id, from_machine, from_path, to_machine,
           to_path
    FROM record_updates;

-- Their indexes and triggers go with them.
DROP TABLE record_relationships;
DROP TABLE record_updates;
DROP TABLE records;
ALTER TABLE new_records RENAME TO records;
ALTER TABLE new_record_relationships RENAME TO record_relationships;
ALTER TABLE new_record_updates RENAME TO record_updates;

CREATE UNIQUE INDEX record_tree_parent ON record_relationships(from_id) WHERE behaviour = 'tree';
CREATE UNIQUE INDEX record_group_membership ON record_relationships(from_id, kind) WHERE behaviour = 'group';
CREATE TRIGGER record_relationship_endpoints_immutable
BEFORE UPDATE ON record_relationships
BEGIN SELECT RAISE(ABORT, 'Record relationship endpoints are immutable'); END;
