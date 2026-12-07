# Forge tracks work and never gates it on judgement

- **Status:** Accepted
- **Date:** 2026-12-01
- **Supersedes:** [ADR-005](0005-autonomous-task-dispatch-recovery.md), [ADR-007](0007-assignment-capability-delivery-to-pi.md), [ADR-008](0008-operator-selected-dispatch-workspaces.md), [ADR-009](0009-spec-start-gates-initial-plan-execution.md), [ADR-010](0010-operator-forced-record-completion.md), [ADR-011](0011-derive-stacks-from-builds-on-relationships.md), [ADR-012](0012-implementation-agents-do-not-judge-their-own-work.md)

Forge was built to run work by itself: it dispatched Agents into Herdr under Agent Profiles, held them to Assignments, carried code between Tasks through Stacks, and refused completion until evidence-bound Checks passed. [ADR-013](0013-forge-never-starts-work-by-itself.md) switched the loop off, but the machinery still shaped every day: Checks from a template blocked `done`, early completion needed `--force`, Done could not be reopened, and opening a Task read Git. Agents now start by hand and talk through the broker, so Forge only needs to track the work. We removed dispatch, Assignments, Agent Profiles, Herdr code, Stacks, Execution Mode, Check Templates, attempts and forced completion rather than keep them unsupported, because unused gates still refuse real work and still have to be documented, migrated and tested.

What survives is the structure a tracker needs, and nothing that judges the work:

- **The draft-Spec gate.** An Open Spec is a draft; its Tasks cannot start. Starting a Spec validates nothing.
- **Prerequisites refuse only `start`.** Waits-For is the only prerequisite link. A Record starts only when every direct prerequisite is Done, and `start` and `ready` share that rule. Prerequisites never refuse `done`.
- **Unfinished children refuse `done`**, with no override. Nothing else refuses completion: Checks and Findings are optional notes that never refuse or change any operation.
- **No stored owner.** Anyone moves a Record. A successful `start` plus a Comment is the claim; two agents can still both believe they hold a Task if one ignores a refused `start`.

`record reopen` returns In Progress or Done work to Open, keeping the old Completion Resolution in the Update Log. Forge stores no branch, base commit or owner, so where a Task's code starts is skill practice recorded in Bodies, resolutions and Comments. Past forced completions, Checks and Findings stay readable; the 32 tables that only served autonomy are dropped by the schema 20 to 21 step and remain in the archived old database.

## Considered Options

- **Keep the autonomy code switched off.** Rejected: it kept refusing ordinary completion and made every change pay for code nothing runs.
- **Keep blocking Checks without dispatch.** Rejected: a judgement belongs to the reviewer recording it, not to a gate, and a pass Forge cannot verify proves nothing.
- **Keep Stacks or a stored owner for coordination.** Rejected: both need Forge to watch Git or Agents, which [ADR-013](0013-forge-never-starts-work-by-itself.md) rules out.
