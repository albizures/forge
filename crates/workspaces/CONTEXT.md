# Workspaces

The Workspaces context covers the folders on one machine where agents work: the Workspace Roots
where their sessions start, the Projects linked in them, and the Managed Worktrees made from those
Projects' Repositories. It knows nothing of Records, and of what it keeps only a Project Id means
anything on another machine.

## Language

### Workspaces and Projects

**Workspace**:
A **Workspace Id** naming a **Workspace Root** on this machine. It owns no **Projects**; it links
**Repositories** under its root to them.
_Avoid_: Forge Workspace, workspace folder

**Workspace Id**:
The one immutable identifier of a **Workspace**, chosen by the user. It means something only on this
machine, and no other Tool reads it.
_Avoid_: Workspace name, Workspace slug, Workspace label

**Workspace Root**:
The folder on this machine where agent sessions for a **Workspace** start, and which contains every
**Repository** of the Workspace's **Project Links**. No two Workspace Roots overlap.
_Avoid_: Project Root, workspace path, workspace directory

**Project**:
What a body of work is about, named by a **Project Id**. Here it is known only through its **Project
Links**.
_Avoid_: repo, Repository, package

**Project Id**:
The one immutable identifier of a **Project**, chosen by the user and shared by convention with
every Tool that names Projects.
_Avoid_: Slug, Project Reference, project name

**Project Link**:
A **Project**'s place in one **Workspace**: one **Repository** under its root and an optional
**Setup Hook**. A Project has at most one in a Workspace, and may have one in each of several.
_Avoid_: link, linked worktree, registration

**Repository**:
The local git repository a **Project Link** names: the top level of a main worktree, inside its
**Workspace Root**. It is identified by where it is on this machine, not by its remote.
_Avoid_: Project, Project Root, clone, Remote URL

### Managed Worktrees

**Managed Worktree**:
A linked git worktree of a **Project Link**'s **Repository** that forge-workspaces made, or adopted, at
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
The state of a **Managed Worktree** ready for work: its **Setup Hook** succeeded, or its **Project
Link** had none.
_Avoid_: active, claimed, done

**cleanup-required**:
The state of a **Managed Worktree** whose making failed partway. Creating it again clears what was
left and starts over.
_Avoid_: failed, broken, orphaned

**Worktree Id**:
The identifier a caller gives a **Managed Worktree**, unique within its **Project Link**, immutable and
reusable once that Managed Worktree is removed. It follows the **Workspace Id** rule, so a caller
may use any id of its own that fits, but forge-workspaces gives it no other meaning.
_Avoid_: Record id, task id, worktree name

**Worktree Branch**:
The branch checked out in a **Managed Worktree**, always named by the caller. forge-workspaces
neither owns, stores nor deletes it.
_Avoid_: Task Branch, default branch

**Worktree Root**:
The reserved `.forge-workspaces` folder in a **Workspace Root** that holds the **Managed
Worktrees**, grouped by **Project Id** and **Worktree Id**, and that every enclosing repository ignores.
_Avoid_: worktrees folder, `.forge`

**Worktree Safety Assessment**:
The facts that say whether removing a **Managed Worktree** could lose work, the blockers among
them, and whether it is removable without force.
_Avoid_: safety check, removal check, health

**Setup Hook**:
An optional shell command of a **Project Link** that prepares a new **Managed Worktree**, run by the
caller in its own environment. Until it succeeds, the Managed Worktree stays **hook-pending**.
_Avoid_: Project Setup Hook, post-create hook, install script
