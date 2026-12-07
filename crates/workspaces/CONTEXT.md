# Workspaces

The Workspaces context covers the folders on one machine where agents work: the Workspace Roots
where their sessions start, the Projects in them, and the Managed Worktrees made from those
Projects' Repositories. It knows nothing of Records and keeps nothing that would make sense on
another machine.

## Language

### Workspaces and Projects

**Workspace**:
A **Workspace Id** with a **Workspace Root** on this machine, grouping the **Projects** found under
that root.
_Avoid_: Forge Workspace, workspace folder

**Workspace Id**:
The one immutable identifier of a **Workspace**, chosen by the user and shared by convention with
every Tool that names Workspaces. It has no display name and is never renamed.
_Avoid_: Workspace name, Workspace slug, Workspace label

**Workspace Root**:
The folder on this machine where agent sessions for a **Workspace** start, and which contains every
**Repository** of the Workspace's **Projects**. No two Workspace Roots overlap.
_Avoid_: Project Root, workspace path, workspace directory

**Project**:
A **Slug** within a **Workspace**, bound on this machine to one **Repository**, with an optional
**Setup Hook**. The same word, and the same **Project Reference**, name a Project in other Tools.
_Avoid_: repo, Repository, package

**Slug**:
The immutable identifier of a **Project** within its **Workspace**, following the same rule as a
**Workspace Id**.
_Avoid_: project name, project id

**Project Reference**:
`<workspace-id>/<slug>`: the **Workspace Id** and **Slug** that name one **Project** from anywhere,
and the form agents pass between Tools.
_Avoid_: project path, qualified slug, project key

**Repository**:
The local git repository a **Project** is bound to: the top level of a main worktree, inside its
**Workspace Root**. It is identified by where it is on this machine, not by its remote.
_Avoid_: Project, Project Root, clone, Remote URL

### Managed Worktrees

**Managed Worktree**:
A linked git worktree of a **Project's** **Repository** that forge-workspaces made, or adopted, at
the fixed place for its **Worktree Id** in the **Worktree Root**. It is always in one of four
states: `creating`, `hook-pending`, `ready` or `cleanup-required`.
_Avoid_: Checkout, worktree claim, task worktree

**creating**:
The state of a **Managed Worktree** whose making has begun and may not have finished, as after a
crash. Creating it again treats it as **cleanup-required**.
_Avoid_: pending, new

**hook-pending**:
The state of a **Managed Worktree** that git has made and whose **Setup Hook** has not yet
succeeded in it.
_Avoid_: unready, setting up

**ready**:
The state of a **Managed Worktree** ready for work: its **Setup Hook** succeeded, or its **Project**
had none.
_Avoid_: active, claimed, done

**cleanup-required**:
The state of a **Managed Worktree** whose making failed partway. Creating it again clears what was
left and starts over.
_Avoid_: failed, broken, orphaned

**Worktree Id**:
The identifier a caller gives a **Managed Worktree**, unique within its **Project**, immutable and
reusable once that Managed Worktree is removed. It follows the **Workspace Id** rule, so a caller
may use any id of its own that fits, but forge-workspaces gives it no other meaning.
_Avoid_: Record id, task id, worktree name

**Worktree Branch**:
The branch checked out in a **Managed Worktree**, always named by the caller. forge-workspaces
neither owns, stores nor deletes it.
_Avoid_: Task Branch, default branch

**Worktree Root**:
The reserved `.forge-workspaces` folder in a **Workspace Root** that holds the **Managed
Worktrees**, grouped by **Slug** and **Worktree Id**, and that every enclosing repository ignores.
_Avoid_: worktrees folder, `.forge`

**Worktree Safety Assessment**:
The facts that say whether removing a **Managed Worktree** could lose work, the blockers among
them, and whether it is removable without force.
_Avoid_: safety check, removal check, health

**Setup Hook**:
An optional shell command of a **Project** that prepares a new **Managed Worktree**, run by the
caller in its own environment. Until it succeeds, the Managed Worktree stays **hook-pending**.
_Avoid_: Project Setup Hook, post-create hook, install script
