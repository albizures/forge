# Forge Workspaces

A **Forge Workspace** groups Projects and Records beneath one fixed canonical
filesystem root.

## Start with local planning

Create an existing directory containing a main Git checkout at
`/repos/personal/api`, with an `origin` remote and an initial commit. Substitute
those paths below. Then run:

```sh
forge workspace add personal --root /repos/personal --name 'Personal projects'
forge workspace list --json
forge workspace show --workspace personal --json
forge add project /repos/personal/api api --workspace personal
forge here --project personal/api --json
forge spec open --body 'Deliver the API' --project personal/api
forge ready --workspace personal --planning --json
```

Use the returned Spec ID with `forge task under-spec --spec <spec-id> --body
'Implement the API' --workspace personal`. See [Records](records.md) for planning,
relationships and lifecycle.

## Manage registrations and selection

```sh
forge workspace here
forge workspace here --workspace personal
forge workspace rename personal 'Personal work'
forge workspace add empty --root /repos/empty
forge workspace remove empty
```

These are independent examples: `/repos/empty` must exist and must not overlap
any other Workspace. IDs and roots are immutable; only the nonblank display name
can change. Roots must resolve at registration. Equal, ancestor and descendant
canonical roots, including aliases through symlinks, are rejected.

Selection is explicit `--workspace <id>` first, otherwise canonical client cwd
containment. A qualified Project reference such as `personal/api` also selects
its Workspace. Conflicting explicit selectors fail; explicit selection overrides
cwd even when cwd belongs to another Workspace. There is no persisted default.
Outside registered roots, commands requiring selection need an explicit selector;
bare Record IDs do not select a Workspace. Discovery (`workspace list`) and
registration do not require a selected Workspace. The daemon never substitutes
its own cwd for the client's.

A local Project slug is unique only within its Workspace: `personal/api` and
`work/api` are independent identities. Within a selected Workspace, `--project
api` selects its local Project. Without an explicit Project, `forge here` selects
the deepest containing canonical Project root. A Workspace directory outside all
its Projects has no inferred Project. Creation still requires its documented
Project or parent arguments; cwd is not implicit creation scope.

Selection is routing for a trusted operator, **not authentication or OS/process
isolation**. Keep the unauthenticated operator endpoint restricted to trusted
clients. Worktrees separate checkouts, not hostile processes running as your user.

## Filesystem and Record boundaries

A Project root may equal the Workspace root or nest beneath another Project
root, but must be a distinct main Git checkout with an `origin` remote. A checkout
subdirectory, duplicate canonical root, external path or symlink escape is
rejected. Neither manually created nor Forge-created linked Worktrees can be
registered as Projects. See [Projects](projects.md).

Managed Worktrees have exactly this layout, including for nested Projects:

```text
<workspace-root>/.forge/worktrees/<project-slug>/<record-id>
```

The reserved subtree is relative to the Workspace, not each Project. Other
`.forge` metadata directories are not reserved against Project registration.
Placement overrides and a global worktree base are unavailable. Forge validates
canonical existing ancestors before Git/filesystem effects, rejecting redirected
or dangling symlinks; force and recovery cannot bypass that validation. Unrelated
manual Git operations are not policed. See [Managed Worktrees](worktrees.md).

Every Record, including Projectless Records, Initiatives and Wayfinders, belongs
to one Workspace. Multi-Project scope, children, dependencies, provenance and
Initiative membership cannot cross Workspaces. Empty Project scope means
Workspace-local planning, not daemon-wide work.

## Project settings

| Owner | Settings |
| --- | --- |
| Project | Check Template and setup hook |
| Immutable Task Check | Pinned Agent Profile revision, kept from earlier Forge versions |

Forge starts nothing by itself. `ready` is workflow readiness, not a promise that
any work will start.

## Non-destructive removal and development stores

Removal requires no Projects, Records, Assignments or retained resources.
Removal deletes only an empty registration, never root files or repositories. Workspace-root relocation, Project reparenting
and cascading deletion are unavailable.

Opening an unversioned or incompatible store fails with `fresh-store-required`
before initialization, without conversion, deletion, reset, or adoption into a
default Workspace. Restart of the current marked schema retains durable facts.
Preserve existing evidence before changing stores; a fresh store is not a way to
reconcile an uncertain old agent. Any separate operator reset first requires safe
ownership retirement and retained-resource reconciliation.

For an existing Assignment's
bounded bootstrap, reads and actions, see [Assignment context](assignment-context.md).
