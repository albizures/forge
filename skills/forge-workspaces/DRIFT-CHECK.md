# Drift check

Compares the Projects of forge-workspaces with those of forge-records, of forge-memory, or of each in turn. The Tools share Project Ids by convention only.

Check a pair only when the user says they use those two Tools together; that both are installed is not enough. Never compare forge-records with forge-memory.

## Gather

From any folder, forge-workspaces and the other Tool of each pair you check:

```sh
forge-workspaces project list --all-workspaces --json
forge-records project list --json
forge-memory project list --json
```

- forge-workspaces gives one entry per Project Link: the Project's `id`, its `workspace`, `repository_path` and `facts`. A Project linked in several Workspaces has several entries.
- forge-records gives each Project's `id` and its Remote URL, `remote_url`, null when unset.
- forge-memory gives each Project's `id` and nothing else.

If a command fails, report it and leave out its pair, or every pair if it is forge-workspaces: a check without both Tools proves nothing.

For the forge-records pair only, then read `origin` in every `repository_path`:

```sh
git -C /home/me/work/factory/forge remote get-url origin
```

`No such remote 'origin'` means the Repository has none. A Project Link whose `facts` hold `repository-missing` has no folder to read: its `origin` is unknown.

## Compare

For each pair, go through every Project Id that either of its Tools has:

| Found | Report as | Fix |
|---|---|---|
| Linked in forge-workspaces, missing from forge-records | drift | `forge-records project add <project-id>` |
| Linked in forge-workspaces, missing from forge-memory | drift | `forge-memory project add <project-id>` |
| In forge-records or forge-memory, linked in no Workspace | note | none needed: a Project may have no Repository on this machine |
| In forge-records, `remote_url` is set and equals the `origin` of none of the Project's linked Repositories | note | if the label is wrong, `forge-records project edit <project-id> --remote-url <origin>` or `--clear-remote-url` |

Compare Remote URLs exactly, as text. Skip that row for an unset `remote_url` or a Project with no Project Links. If none matches but some `origin` is unknown, say it couldn't be checked.

## Report and fix

Report each pair by itself. List its drift first, each with its Project Id, its Workspaces and its fix, then the notes apart. If nothing disagrees, say so.

An id linked in forge-workspaces was confirmed when it was registered, so you may run its `forge-records project add <project-id>` or `forge-memory project add <project-id>` yourself, and say that you did. First look at the Projects that only the other Tool of the pair has: if one may be the same Project under another id, ask instead. Every other fix is the Operator's.
