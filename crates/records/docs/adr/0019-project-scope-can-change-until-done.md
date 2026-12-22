# A Record's Project Scope can change until it is Done

- **Status:** Accepted
- **Date:** 2026-12-22
- **Supersedes in part:** [ADR-002](0002-record-comments-and-update-log.md): "Project Scope remains immutable and therefore has no scope-change Record Updates".

A Record's Project Scope was fixed when it opened. That fails for work whose reach is found along the way, above all a Wayfinder: a map exists because the whole route isn't visible yet, so learning halfway that another repository is involved is normal. The map couldn't gain that Project and, since a child's scope is part of its parent's, couldn't hold a ticket for it either. The ways out were to guess every Project up front or to abandon the map for a second one.

`record project add` and `record project remove` now change the Project Scope of an Open or In Progress Record, one Project at a time. The rule is the same for every Record Type and Scheme Version: the type's Project Count is the only limit that depends on the type. Every rule between Records holds at all times, whatever the other Record's status. A change that would break one is refused, only the named Record changes, and each change commits with its Record Update.

**Removal is allowed, but not from under a Record that relies on the Project.** Without it, a mistaken addition would list the Record under the wrong Project and keep that Project registered for good. It is refused while a child, or a Record waiting for this one through a `within` pair, has the Project. A Done one counts too, so a map still shows every Project its work really involved.

**A Projectless Record stays Projectless, and no scope becomes empty.** `--no-projects` is a deliberate choice, not a scope still to be filled in. A first Project would also leave the Record's Projectless children outside the rule that a child's scope is empty only when its parent's is. The last Project can't be removed for the same reason in reverse: a Record must not become Projectless by accident.

**A Done Record keeps its scope as it was recorded.** Reopen it to correct a mistake, then finish it again.

## Considered Options

- **Adding only, never removing**: rejected. A mistaken addition would be permanent, and `project remove` would refuse that Project forever.
- **A Scheme setting that allows or forbids scope changes by type**: rejected. Project Count already keeps a Spec at one Project and a Task at one at most, and no type needs a different rule. A setting would also leave Records pinned to older Scheme Versions without the change.
- **Cascading a change to children**: rejected. An old question would claim to concern a repository it never considered, and one command would rewrite many Records. New children take the parent's present scope by default, and an existing one is changed by its own command.

## Consequences

- The Update Log gains `project-added` and `project-removed`, each with the Project Id. The id is history: it doesn't keep the Project registered. The log's kinds are fixed in its table, so every Board migrates once (`to-schema-4`).
- An addition goes from the parent down and a removal from the children up, one command per Record.
- A Spec's or Task's one Project can't be swapped. Work for another Project is other work: open a new Record.
- A Project a Task under a map holds can't leave the map, since the Task can't give it up.
