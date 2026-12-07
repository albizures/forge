CREATE TABLE checks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    record_id INTEGER NOT NULL REFERENCES records(id),
    name TEXT NOT NULL,
    verdict TEXT NOT NULL CHECK (verdict IN ('pass', 'fail')),
    message TEXT NOT NULL,
    author TEXT,
    created_at_millis INTEGER NOT NULL
);
CREATE INDEX checks_of_record ON checks(record_id, id);
CREATE TABLE findings (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    record_id INTEGER NOT NULL REFERENCES records(id),
    state TEXT NOT NULL CHECK (state IN ('open', 'resolved'))
);
CREATE INDEX findings_of_record ON findings(record_id, id);
CREATE TABLE finding_activities (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    finding_id INTEGER NOT NULL REFERENCES findings(id),
    action TEXT NOT NULL CHECK (action IN ('raise', 'resolve', 'reopen')),
    message TEXT NOT NULL,
    author TEXT,
    created_at_millis INTEGER NOT NULL
);
CREATE INDEX activities_of_finding ON finding_activities(finding_id, id);
