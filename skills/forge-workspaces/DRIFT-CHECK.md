# Drift check

forge-workspaces and forge-records name the same Projects by convention only, and neither reads the other. Check that they agree on this machine when the Operator asks, and after a Project was registered or moved. Never run it at session start.

The check only reports. It never registers, links or edits anything, not even to fix what it finds: each finding names the command that would fix it, for the Operator to run.

## Gather

From any folder:

```sh
forge-workspaces workspace list --json
forge-records project list --json
```

forge-workspaces gives each Workspace's `id` and `root`; forge-records is one board without Workspaces, and gives each Project's `id` and its Remote URL, `remote_url`, null when unset.

If either Tool fails with `daemon-unavailable`, stop and tell the Operator: a check without both Tools proves nothing.

For each Workspace, go to its Workspace Root. Inside another Workspace's root, `--workspace` is refused with `other-workspace`.

```sh
cd /home/me/work/factory
forge-workspaces project list --workspace factory --json
```

It gives each Project's `id`, its `repository_path` and `facts`. Then go to each `repository_path`:

```sh
cd /home/me/work/factory/forge
git remote get-url origin
```

- `git` fails with `No such remote 'origin'` when the Repository has none.
- A Project whose `facts` hold `repository-missing` has no folder to visit: report it and skip check 2 for it.

## Checks

1. **Projects in only one Tool**, compared by Project Id.
   - Only in forge-workspaces: drift. Fix: `forge-records project add <project-id>`.
   - Only in forge-records: a note, not drift. This machine may hold no Repository for it.
2. **Remote URL.** A set `remote_url` must equal the live `origin` exactly; an unset one passes. A different `origin`, or none, is drift. Fix: `forge-records project edit <project-id> --remote-url <origin>`, or `forge-records project edit <project-id> --clear-remote-url`.

## Report

List each drift finding with its Project Id, its Workspace Id where there is one, what each Tool or git said, and its fix command. List the notes apart. If nothing disagrees, say so. Leave every fix to the Operator, even one that looks safe.
