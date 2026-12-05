---
Status: accepted
---

# Rollback is a contract command the target build runs

Rolling a Tool back in a Profile must undo its store migration, but backups belong to the Tool and forgeup knows the Tool Contract, never a particular Tool's storage. So the Tool Contract gains a fifth part, `forge-<tool> contract restore --dir <dir>`, and forgeup runs it with the **target** build, the version being rolled back to, before re-pinning that version. Only the target knows which stores it can open; a newer build cannot know about versions released after it, so the target build is the one that can pick the right backup.

## Considered Options

- **A backup-location convention forgeup acts on**: rejected. forgeup would copy files whose layout and format are each Tool's own, which ties it to particular Tools and breaks the open set of Tools it manages.
- **Rollback only re-pins, and the old build refuses the newer store**: rejected. After any migration the old build exits 8, so rollback would only work when it wasn't needed.

## Consequences

- Every Tool implements `contract restore`, even one with no store, where it does nothing.
- Restore never deletes: the store it replaces is set aside in the Tool's directory, so later writes leave the live store but stay recoverable by hand.
- A Profile remembers one previous pin, the link `forge-<tool>.previous`, and rollback uses it up; rolling back two versions is an explicit `pin`, after which the store refuses with exit 8.
