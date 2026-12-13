-- One row per Memory. AUTOINCREMENT, so that the Memory Identifier of a removed one is never used
-- again. Times are milliseconds since the Unix epoch, and `written` is when the Summary or Body last
-- changed. The state is worked out when read and is not here. The daemon checks the text's whole
-- rules; these are its limits: characters for a Summary and an author, bytes for a Body.
CREATE TABLE memories (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    summary TEXT NOT NULL UNIQUE CHECK (length(summary) BETWEEN 1 AND 200),
    body TEXT CHECK (body IS NULL OR octet_length(body) BETWEEN 1 AND 4096),
    author TEXT CHECK (author IS NULL OR length(author) BETWEEN 1 AND 100),
    created INTEGER NOT NULL,
    written INTEGER NOT NULL
) STRICT;

-- One row per Project in a Memory's Project Scope. A Memory without any applies everywhere.
CREATE TABLE project_scopes (
    memory INTEGER NOT NULL REFERENCES memories (id) ON DELETE CASCADE,
    project TEXT NOT NULL REFERENCES projects (id),
    PRIMARY KEY (memory, project)
) STRICT;
CREATE INDEX project_scopes_by_project ON project_scopes (project);

-- One row per Confirmation of a Memory's current text, in the order they were made.
CREATE TABLE confirmations (
    id INTEGER PRIMARY KEY,
    memory INTEGER NOT NULL REFERENCES memories (id) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    author TEXT CHECK (author IS NULL OR length(author) BETWEEN 1 AND 100)
) STRICT;
CREATE INDEX confirmations_by_memory ON confirmations (memory);
