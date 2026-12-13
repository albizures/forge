# Drift check

Compares the Projects of forge-workspaces and forge-records, which share Project Ids by convention only. It is for a user who says they use the two Tools together: to anyone else a difference means nothing, so if you don't know, ask first. Run it when the Operator asks, or after a Project's registration changed, never at session start.

## Gather

From any folder:

```sh
forge-workspaces project list --all-workspaces --json
forge-records project list --json
```

- forge-workspaces gives one entry per link: the Project's `id`, its `workspace`, `repository_path` and `facts`. A Project linked in several Workspaces has several entries.
- forge-records gives each Project's `id` and its Remote URL, `remote_url`, null when unset.

If either command fails, stop and report it: a check without both Tools proves nothing.

Then read `origin` in every `repository_path`:

```sh
git -C /home/me/work/factory/forge remote get-url origin
```

`No such remote 'origin'` means the Repository has none. A link whose `facts` hold `repository-missing` has no folder to read: its `origin` is unknown.

## Compare

Go through every Project Id that either Tool has:

| Found | Report as | Fix |
|---|---|---|
| Linked in forge-workspaces, missing from forge-records | drift | `forge-records project add <project-id>` |
| In forge-records, linked in no Workspace | note | none needed: a Project may have no Repository on this machine |
| `remote_url` is set and equals the `origin` of none of the Project's linked Repositories | note | if the label is wrong, `forge-records project edit <project-id> --remote-url <origin>` or `--clear-remote-url` |

Compare Remote URLs exactly, as text. Skip that row for an unset `remote_url` or a Project with no links. If none matches but some `origin` is unknown, say it couldn't be checked.

## Report and fix

List the drift first, each with its Project Id, its Workspaces and its fix, then the notes apart. If nothing disagrees, say so.

An id linked in forge-workspaces was confirmed when it was registered, so you may run its `forge-records project add <project-id>` yourself, and say that you did. First look at the Projects only in forge-records: if one may be the same Project under another id, ask instead. Every other fix is the Operator's.
