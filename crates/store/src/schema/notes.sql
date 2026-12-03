CREATE TABLE IF NOT EXISTS checks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    record_id INTEGER NOT NULL REFERENCES records(id),
    name TEXT NOT NULL,
    verdict TEXT NOT NULL CHECK (verdict IN ('pass', 'fail')),
    message TEXT NOT NULL,
    author TEXT,
    created_at_millis INTEGER NOT NULL,
    labels TEXT NOT NULL DEFAULT '[]',
    invalidated INTEGER NOT NULL DEFAULT 0 CHECK (invalidated IN (0, 1)),
    migrated INTEGER NOT NULL DEFAULT 0 CHECK (migrated IN (0, 1))
);
CREATE INDEX IF NOT EXISTS checks_of_record ON checks(record_id, id);
CREATE TABLE IF NOT EXISTS findings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    record_id INTEGER NOT NULL REFERENCES records(id),
    state TEXT NOT NULL CHECK (state IN ('open', 'resolved')),
    labels TEXT NOT NULL DEFAULT '[]',
    migrated INTEGER NOT NULL DEFAULT 0 CHECK (migrated IN (0, 1))
);
CREATE INDEX IF NOT EXISTS findings_of_record ON findings(record_id, id);
CREATE TABLE IF NOT EXISTS finding_activities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    finding_id INTEGER NOT NULL REFERENCES findings(id),
    action TEXT NOT NULL CHECK (action IN ('raise', 'resolve', 'reopen', 'note')),
    message TEXT NOT NULL,
    author TEXT,
    created_at_millis INTEGER NOT NULL,
    labels TEXT NOT NULL DEFAULT '[]'
);
CREATE INDEX IF NOT EXISTS activities_of_finding ON finding_activities(finding_id, id);
