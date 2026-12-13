# forge-memory

forge-memory keeps Memories: provisional facts that agents learn in one session and need in later
ones, until each reaches the docs or is dropped. Terms are in its [glossary](CONTEXT.md); why no
Memory is permanent is in [ADR-0001](docs/adr/0001-memories-are-provisional.md). It is a Tool of the
Forge family, named `memory`, and follows the [Tool Contract](../../docs/tool-contract.md).

Everything is kept in one directory: the socket `memory.sock`, the lock `memory.lock`, the database
`memory.sqlite3`, `backups/` and `set-aside/`. Under forgeup it is the Profile's, by default
`~/.local/share/forge/profiles/default/memory/`.

## Restore a backup

The daemon refuses to start, and leaves everything untouched, when `memory.sqlite3` is damaged, not a
memory database, has a write-ahead log, is of an unknown or newer schema, or is missing while backups
or a journal of it exist. It then exits with code 8, as after a failed migration, and forgeup does not
start it again. Find out which it was:

```sh
forgeup logs memory --lines 20
```

Restoring is not always the answer:

- A database of a newer schema needs the newer binary, or a rollback, which restores a backup by
  itself if it has to.
- A failed migration left the database unchanged. The previous build still runs on it, so roll back
  without restoring.

Restoring loses every change made since the backup. Put the present database in `set-aside/`, with its
journal if it has one, and copy your backup into its place:

```sh
forgeup stop memory
cd ~/.local/share/forge/profiles/default/memory
ls . backups set-aside
mkdir -p -m 700 set-aside
mv memory.sqlite3 set-aside/by-hand-2026-12-01.sqlite3
mv memory.sqlite3-journal set-aside/by-hand-2026-12-01.sqlite3-journal
cp backups/by-hand-2026-12-01.sqlite3 memory.sqlite3
forgeup start memory
forge-memory daemon status
```

- Try both `mv` commands, even if the database is missing: a journal that stayed could be applied to
  the restored database. Each fails harmlessly if its file does not exist.
- The daemon never reads `set-aside/`, and nothing in it counts as a backup or a journal. Use a name
  there that is not taken.
- A backup of an older schema is migrated at start, after another backup.

To start with an empty database instead, put `memory.sqlite3` and its journal in `set-aside/`, and
everything in `backups/` too, since no new database is made while backups exist.
