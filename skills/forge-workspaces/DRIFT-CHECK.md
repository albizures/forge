# Drift check

forge-workspaces and forge-records name the same Workspaces and Projects by convention only, and neither reads the other. Check that they agree on this machine when the Operator asks, and after a Workspace or Project was registered or moved. Never run it at session start.

The check only reports. It never registers, links or edits anything, not even to fix what it finds: each finding names the command that would fix it, for the Operator to run.

## Gather

From any folder:

```sh
forge-workspaces workspace list --json
forge-records workspace list --json
```

forge-workspaces gives each Workspace's `id` and `root`; forge-records gives only `id`s.

If either Tool fails with `daemon-unavailable`, stop and tell the Operator: a check without both Tools proves nothing.

For each Workspace Id both Tools know, go to its Workspace Root. Inside another Workspace's root, `--workspace` is refused with `other-workspace`.

```sh
cd /home/me/work/factory
forge-workspaces project list --workspace factory --json
forge-records project list --workspace factory --json
forge-records here --json
```

- forge-workspaces gives each Project's `id`, the Project Id, its `repository_path` and `facts`; forge-records gives each `reference` and its Remote URL, `remote_url`, null when unset.
- `here` takes no folder: it reads the current one and gives the `workspace` its Workspace Marker selects, with the marker at `source.path`. Don't add `--workspace` to it, which would hide the marker.

Then go to the `repository_path` of each Project forge-workspaces lists:

```sh
cd /home/me/work/factory/forge
forge-records here --json
git remote get-url origin
```

- `git` fails with `No such remote 'origin'` when the Repository has none.
- A Project whose `facts` hold `repository-missing` has no folder to visit: report it and skip checks 3 and 4 for it.

## Checks

For each Workspace Id:

1. **Workspace Ids in only one Tool.**
   - Only in forge-records: a note, not drift. forge-records serves every machine, and this one may hold no root for it.
   - Only in forge-workspaces: drift. Fix: `forge-records workspace add <id>` (a repeat changes nothing), then `forge-records workspace link <id> <root>`.
2. **Projects in only one Tool**, for every Workspace both Tools know. `forge` in forge-workspaces is `factory/forge` in forge-records. Drift either way.
   - Only in forge-workspaces. Fix: `forge-records project add <project-id> --workspace <id>`.
   - Only in forge-records. Fix: `forge-workspaces project add <project-id> <repository-path> --workspace <id>`, with the Repository's path on this machine.
3. **Markers.** `here` from the root and from each Repository must give that same Workspace Id. Where the marker sits isn't fixed: one at the root and committed ones inside Repositories both pass.
   - `workspace-selection-required`: no marker. Fix: `forge-records workspace link <id> <root>`.
   - Another Workspace Id: the marker at `source.path` links the wrong Workspace. Fix: `forge-records workspace unlink <folder>` for the folder holding it; if it is committed, removing it is a commit in that Repository.
4. **Remote URL.** A set `remote_url` must equal the live `origin` exactly; an unset one passes. A different `origin`, or none, is drift. Fix: `forge-records project edit <reference> --remote-url <origin>`, or `forge-records project edit <reference> --clear-remote-url`.

## Report

List each drift finding with its Workspace Id, its Project where there is one, what each Tool or git said, and its fix command. List the notes apart. If nothing disagrees, say so. Leave every fix to the Operator, even one that looks safe.
