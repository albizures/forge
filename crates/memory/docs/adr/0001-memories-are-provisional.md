# Memories are provisional

No Memory is permanent. Each one ends in the docs or is dropped, and is deleted either way. "The docs" include any lasting instruction file, such as a repo's docs, a workspace's `AGENTS.md` or the user-level `CLAUDE.md`, so every Memory has somewhere to go. What to review follows from use and age: a Memory that a later session confirmed is a Promotion Candidate, and one that nobody wrote or confirmed for 30 days is Stale and no longer loads. Both states are derived when read, never stored or set by hand. Without an end, facts that belong in the docs would stay in a private store, and wrong or old ones would keep loading as if they were true.

## Considered Options

- **A Memory as whatever has no better home**: rejected. It defines by elimination and hides that Records live as long as the work, docs last, and Memories are on their way to the docs.
- **Keep Revisions, or supersede instead of editing**: rejected. It is too much for short-lived facts.
- **Closed states with a reason, such as promoted or dropped**: rejected. A promoted fact lives in the docs and their git history, and a dropped one is worth nothing.
- **Delete Stale Memories automatically**: rejected. A month away would lose facts silently.
- **Scan for secrets**: rejected. It misses some and gives false assurance. The skill tells agents not to write them.

## Consequences

- The Tool cannot undo a bad rewrite or a wrong removal. `edit` and `remove` print the previous Memory, so only the caller's transcript still has it.
- No scope means "everything in this Workspace": a Memory applies to the Projects it names, or everywhere.
