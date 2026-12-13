-- One row per Project registered here. Only its Project Id is kept.
CREATE TABLE projects (
    id TEXT PRIMARY KEY NOT NULL CHECK (length(id) BETWEEN 1 AND 64)
) STRICT;
