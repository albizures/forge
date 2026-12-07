# forge-workspaces

## Restore a backup

The daemon refuses to start, and leaves everything untouched, when `workspaces.sqlite3` is damaged,
not a workspaces database, has a write-ahead log, is of an unknown or newer schema, or is missing
while backups or a journal of it exist. It then exits with code 8, as after a failed migration, and
forgeup does not start it again. Find out which it was:

```sh
forgeup logs workspaces --lines 20
```

Restoring is not always the answer:

- A database of a newer schema needs the newer binary. To go back to the older one instead, roll
  back with forgeup: it runs `forge-workspaces contract restore`, which puts back the newest backup
  this build can open and sets the newer database aside in `set-aside/`.
- A failed migration left the database unchanged. The previous build still runs on it, so roll back
  without restoring.

Restoring loses every registration made since the backup. Put the present database in
`set-aside/`, with its journal if it has one, and copy your backup into its place:

```sh
forgeup stop workspaces
cd ~/.local/share/forge/profiles/default/workspaces
ls . backups set-aside
mkdir -p -m 700 set-aside
mv workspaces.sqlite3 set-aside/by-hand-2026-12-01.sqlite3
mv workspaces.sqlite3-journal set-aside/by-hand-2026-12-01.sqlite3-journal
cp backups/by-hand-2026-12-01.sqlite3 workspaces.sqlite3
forgeup start workspaces
forge-workspaces daemon status
```

- Try both `mv` commands, even if the database is missing: a journal that stayed could be applied to
  the restored database. Each fails harmlessly if its file does not exist.
- The daemon never reads `set-aside/`, and nothing in it counts as a backup or a journal. Use a name
  there that is not taken.
- A backup of an older schema is migrated at start, after another backup.
- Workspaces, Projects and Managed Worktrees registered since the backup are gone from the database,
  though their folders stay on disk. Register them again.

To start with an empty database instead, put `workspaces.sqlite3` and its journal in `set-aside/`,
and everything in `backups/` too, since no new database is made while backups exist.
