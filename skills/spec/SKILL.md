---
name: spec
description: Define a Forge Spec from settled grilling or Wayfinder findings. Creating a published Spec's Tasks is refused until planning into Forge returns with Reduce, the planned later change that removes dispatch, Assignments, Agent Profiles, Stacks and blocking Checks.
---

# Spec

Select the mode from the user's request, then read its companion document completely:

- **define** — synthesize settled discussion or Wayfinder findings into one published Spec: [define.md](define.md).
- **to tasks** — refused; planning into Forge returns with Reduce (the planned later change that removes dispatch, Assignments, Agent Profiles, Stacks and blocking Checks): [to-tasks.md](to-tasks.md).

A published Spec is approved for planning. Merely naming a Spec or finding that it has no Tasks does not request task creation. If the intended mode or target is ambiguous, ask rather than choosing work to execute.

For a request to define and create Tasks, run define, stop after publication, and report the to-tasks refusal.

## Shared boundaries

- **Required skill: `forge`.** Resolve it through the agent's available skills and read it for CLI/endpoint selection, scope, relationships, and Record operations. If unavailable, stop and ask the user to install it with `npx skills add albizures/forge --skill forge`; installation is user-controlled.
- Use the project's domain glossary and relevant ADRs.
- Forge owns workflow Records and relationships; change them through its public commands, not backing storage or GitHub issues.
- This skill publishes definitions only. Stop after reporting the created Record ID; Task execution, dispatch administration, worktrees, PR orchestration, and Spec completion belong outside this skill.
