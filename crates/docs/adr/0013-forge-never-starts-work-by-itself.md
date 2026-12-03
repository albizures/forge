# Forge never starts work by itself

- **Amended by:** [ADR-014](0014-forge-tracks-work-and-never-gates-it-on-judgement.md). Reduce removed `forge dispatcher`, Assignments, Agent Profiles, Stacks and blocking Checks, so no command starts an Agent; the decision that the daemon never starts work stands.

Forge's daemon used to observe Herdr and run a periodic loop that nudged idle Agents, launched the next Check, completed Tasks and launched every eligible Dispatched Task. New Project Tasks were Dispatched by default, so creating one was enough to start an Agent. The operator wants Forge to be a tracker: work runs only when a person or Agent asks for that work at that moment.

The daemon starts neither the observer nor the loop, permanently. `forge dispatcher reconcile` and its RPC method are removed, new Project Tasks are Manual, `task unstick` recovers without launching, and `resume` refuses text it can no longer deliver. Only `forge dispatcher dispatch` and `forge dispatcher task-check-acceptance` can start an Agent, each for one explicitly named Record. Both are unsupported and remain only until Reduce, the planned later change that removes dispatch, Assignments, Agent Profiles, Stacks and blocking Checks.

This amends [ADR-0005](0005-autonomous-task-dispatch-recovery.md) and ends the automatic Nudges and Check continuation described by [ADR-0012](0012-implementation-agents-do-not-judge-their-own-work.md). The forced-completion warning of [ADR-0010](0010-operator-forced-record-completion.md) now says that newly eligible dependents wait for an explicit command. Their evidence-preservation, ownership and verdict rules still apply.

## Considered Options

- **A flag, setting or stored value that turns the loop off.** Rejected: whatever can be turned off can be turned back on by accident, and the decision is permanent.
- **Keep watching explicitly dispatched Agents.** Rejected: it keeps the loop, and the step from watching to nudging and relaunching is small.
- **Convert existing Dispatched Tasks in code.** Rejected: the operator converts the few unfinished ones, and the store schema stays unchanged.

## Consequences

- An explicitly dispatched Agent that dies, stalls or never acknowledges is not noticed. The operator watches it, retires it and finishes the work by hand.
- The internal reconcile operation stays in the code without a production caller until Reduce.
- The way back is an older Forge Revision. It has its own store and its own loop, so selecting one may launch work for Tasks still Dispatched there.
