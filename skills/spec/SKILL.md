---
name: spec
description: Define a forge-records Spec from settled grilling or Wayfinder findings, or plan a published Spec into Tasks, including adding missing Tasks to an existing plan.
---

# Spec

Select the mode from the user's request, then read its companion document completely:

- **define**: synthesize settled discussion or Wayfinder findings into one published Spec: [define.md](define.md).
- **to tasks**: break a published Spec into a Linear Task Plan, or add the missing Tasks to its existing plan: [to-tasks.md](to-tasks.md).

A published Spec is approved for planning. Merely naming a Spec or finding that it has no Tasks does not request task creation. If the intended mode or target is ambiguous, ask rather than choosing work to execute.

For a request to define and create Tasks, run define, then to tasks on the new Spec.

## Shared boundaries

- **Required skill: `forge-records`.** Resolve it through the agent's available skills and read it for Workspace and Project scope, relationships, and Record operations. If unavailable, stop and ask the user to install it with `npx skills add albizures/forge --skill forge-records`; installation is user-controlled.
- Use the project's domain glossary and relevant ADRs.
- forge-records owns workflow Records and relationships; change them through its public commands, not backing storage or GitHub issues.
- This skill publishes definitions and plans. Working the Tasks, worktrees, PRs and completing the Spec belong outside it.
