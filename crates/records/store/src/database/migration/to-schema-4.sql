-- The Update Log can name a Project that joined or left a Record's scope. Its list of kinds is a
-- CHECK, so the table is rebuilt; every entry stays as it was. The Project Id is history, and
-- references nothing.
CREATE TABLE new_record_updates (
    id INTEGER PRIMARY KEY NOT NULL,
    record_id INTEGER NOT NULL REFERENCES records(id),
    created_at_millis INTEGER NOT NULL,
    kind TEXT NOT NULL CHECK (kind IN ('created', 'body-edited', 'status-transition', 'relationship-added', 'relationship-removed', 'comment-added', 'comment-deleted', 'reopened', 'check-added', 'check-deleted', 'finding-raised', 'finding-resolved', 'finding-reopened', 'checkout', 'project-added', 'project-removed')),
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
    project_id TEXT,
    CHECK ((from_machine IS NULL) = (from_path IS NULL)),
    CHECK ((to_machine IS NULL) = (to_path IS NULL)),
    CHECK (kind = 'checkout' OR (from_machine IS NULL AND to_machine IS NULL)),
    CHECK ((kind IN ('project-added', 'project-removed')) = (project_id IS NOT NULL))
);
INSERT INTO new_record_updates (id, record_id, created_at_millis, kind, from_status, to_status,
                                related_record_id, comment_id, relationship_kind, message,
                                previous_resolution, check_id, finding_id, from_machine, from_path,
                                to_machine, to_path)
    SELECT id, record_id, created_at_millis, kind, from_status, to_status, related_record_id,
           comment_id, relationship_kind, message, previous_resolution, check_id, finding_id,
           from_machine, from_path, to_machine, to_path
    FROM record_updates;

DROP TABLE record_updates;
ALTER TABLE new_record_updates RENAME TO record_updates;
