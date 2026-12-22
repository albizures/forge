-- Scheme Versions: immutable, numbered versions of a Board's Record Scheme. `definition` is the
-- canonical JSON every rule reads; `source` is the file as registered, and NULL for `default@1`.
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
