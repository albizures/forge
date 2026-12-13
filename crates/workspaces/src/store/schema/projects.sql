-- One row per Project Link. Its Repository path is relative to the Workspace Root ('.' for the root
-- itself), so that moving the root keeps it. A Project has one Repository in a Workspace and
-- a Repository one Project. The column `slug` holds the Project Id, which was once called a Slug.
CREATE TABLE projects (
    workspace TEXT NOT NULL REFERENCES workspaces (id),
    slug TEXT NOT NULL CHECK (length(slug) BETWEEN 1 AND 64),
    repository TEXT NOT NULL CHECK (
        repository = '.' OR (length(repository) > 0 AND substr(repository, 1, 1) <> '/')
    ),
    setup_hook TEXT CHECK (setup_hook IS NULL OR length(setup_hook) > 0),
    PRIMARY KEY (workspace, slug),
    UNIQUE (workspace, repository)
) STRICT;
