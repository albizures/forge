# Dispatcher operations

> **Nothing runs automatically, and dispatch is unsupported.** The daemon never
> starts work by itself: it selects no Task, launches no Agent or next Check, sends
> no Nudge, watches no Agent and completes no Task
> ([ADR 0013](../crates/docs/adr/0013-forge-never-starts-work-by-itself.md)).
> Only `forge dispatcher dispatch` and `forge dispatcher task-check-acceptance` can
> start an Agent, each for one named Record. They remain until Reduce, the planned
> later change that removes dispatch, Assignments, Agent Profiles, Stacks and blocking
> Checks. Text below about scans, reconciliation or Nudges describes internal code that
> nothing calls.

## Explicit dispatch without a watcher

`forge dispatcher dispatch <record-id>` launches one Agent for that Record. Forge
does not watch, nudge, time out or complete that Agent: a lost Agent or a missed
acknowledgement is not detected. Check it in Herdr yourself.

After an accepted outcome, repeating `dispatch` on the Task retires that Agent and
launches the next Check. Once every Check passes, repeating it retires the last Agent,
reports `checks-passed` and launches nothing; the Task stays In Progress.

To finish explicitly dispatched work: retire, switch to manual, complete.

```sh
forge dispatcher assignment-retire <assignment-id>
forge record execution-mode <task-id> manual --expected dispatched \
  --actor operator --message 'Finish by hand' --workspace personal
forge record done <task-id> --resolution 'Implemented and verified' --workspace personal
```

Retire the Agent only when its work is safely committed or kept; unresolved resources
need [Assignment recovery](assignment-recovery.md) first. The switch invalidates the
Task's current Assessments, so pass its Checks again as
[manual work](manual-release.md) before `record done`. If the Agent never started
the Task, run `forge record start` after the switch. A remaining Dispatch Hold does
not block manual completion.

## Ownership of dispatch state

Forge's daemon owns dispatch state and provider resources.
The CLI neither opens dispatch storage nor contacts Herdr directly. Herdr is a
provider adapter: provider state is never proof of Forge Task completion.

## Verified Check-driven Task dispatch

Explicit Task dispatch was enabled following Spec #644's
retained deterministic verification (#660, renewed after provider fixes in #661)
and six-attempt real-provider handback/remediation gate (#661 comment 2).
Before those gates, normal dispatch rejected with
`task-dispatch-unsupported-contract`.
The acceptance command did not enable dispatch or change Execution Mode. This is
a source-release gate, not a per-store flag or a claim that an installed daemon
has been upgraded. Use matched CLI/server builds and verify the deployed Revision.
Any subsequent implementation/review changes require renewed verification.

Explicit application/RPC/CLI requests still reject Manual Tasks with
`manual-dispatch-forbidden` and Projectless Dispatched Tasks with
`dispatch-requires-project`. Unsupported Record Types cannot execute through mode
metadata. See [explicit Execution Mode selection](records.md#explicit-execution-mode);
ordinary operator start never changes a Task's mode. Missing/unusable Check pins,
provider prerequisites, dependencies, holds, capacity and ownership/resources block
execution, with no Manual fallback. `task-dispatch-unsupported-contract` remains
a fail-closed diagnostic for unsupported persistence or unbound provisioning
Assignments; legacy ownership is not converted into Check-bound execution.

### Spec authorization and inspection

An Open Spec is planning-only. Its children cannot start, claim Check attempts or
launch until validated Spec start. In Progress legacy plans are revalidated;
lifecycle alone does not prove cumulative inheritance. Execution gates recheck
parent status, plan structure and exact predecessor evidence transactionally.
See [Spec rules](records.md#relationships-and-lifecycle) and
[inheritance recovery](assignment-recovery.md#spec-parent-and-inheritance-rejections).
Planning starts the validated Spec but never dispatches agents or rolls out profiles.

Task `record show`/`list` distinguish lifecycle, persisted Assignment activity,
Dispatch Hold and remaining Checks. A historical Working state on a closed attempt
is not active work; uncertain retained resources do not establish safe absence.
Inspection is read-only and does not clear holds, retire resources or resume work.
Open, In Progress and Done remain the only lifecycle statuses. Unchanged stacked
output still requires every Check and exact-commit Publication verification, but
no empty PR; see [Stacks](stacks.md#unchanged-repository-output).

### Check attempts and controlled acceptance

For explicit acceptance testing only, `forge dispatcher task-check-acceptance
<task-id> --workspace <id> --json` executes **one** Check-bound attempt. It requires
a clean, active, already prepared Managed Worktree, Dispatched mode, a single
Project, satisfied dependencies, available capacity, no hold and reconciled prior
ownership/resources. Resuming an In Progress Task additionally requires durable
Check-bound Assignment history; lifecycle status or missing ownership alone is
not sufficient. Normal `dispatcher dispatch <task-id>` uses the same guarded
Check execution path, preparing a Managed Worktree first if needed for an eligible
Open Task. After a current passing outcome (including an Implementation Review
Request) or substantive review handback, repeating the explicit command retires the
old agent, reconciles its retained resources, then launches the next required
Check with its pinned profile. `task-check-acceptance` does not create a worktree, and
neither command completes the Task.
Repeating dispatch or acceptance returns the existing Assignment without relaunching it while
no accepted outcome or freshness invalidation is available; both use the same
retirement gate.

Forge selects the first Check without a current pass and atomically reserves its
Assignment and attempt. The Check's immutable pinned profile is authoritative,
not the current Workspace Task selection or template. Missing, policy-less or
unusable pins fail without fallback. Workspace provider configuration and its
verified exact binding remain required.

A review Check worker uses `forge assignment bootstrap --json`. Its trusted context
includes `bound.checkAttempt` (attempt id, Check id, starting generation, input evidence
and Task body), alongside the pinned profile and execution directory. Submit an
`OutcomeInput` JSON file using `forge assignment outcome --file outcome.json
--json`; credentials come only from protected Assignment delivery and `actor` is
replaced with the authenticated Assignment identity. Example file shape (use the
actual context identity/generation and a full commit):

```json
{
  "attempt_id": "<bound.checkAttempt.id>",
  "generation": 1,
  "evidence": {"kind": "repository", "repository": "<bound repository>", "commit": "<40 hexadecimal digits>"},
  "verdict": "pass",
  "actor": "",
  "message": "Deliverables verified",
  "disposition": "complete",
  "findings": [],
  "verifications": []
}
```

An Implementation Assignment may instead finish with `forge assignment request-review`
(optional `--json`), which takes no arguments and carries no verdict. It is accepted
only from an open, acknowledged, bootstrapped Assignment bound to the Implementation
Check; from any other Check it fails with `review-request-not-implementation`. Forge
derives the attempt, generation and evidence itself: it runs the same Task evidence
observation as outcome acceptance (active Managed Worktree, clean tree, recovery
validation, observed HEAD) and rejects a dirty or invalid worktree with
`review-request-worktree-invalid`, recording nothing (no Assessment, hold or progress
change). On acceptance Forge records the Implementation Pass Assessment with the observed
clean HEAD as evidence, attributed to the Assignment and its attempt, through the ordinary
accepted-outcome path (output evidence set, interruption count reset, progress
accounting). The next explicit dispatch retires the Assignment and launches the next Check
as for any accepted Implementation pass. An exact repeat returns the stored result, including
after retirement. An Implementation session ends at its Review Request.

Implementation Agents do not judge their own work ([ADR 0012](../crates/docs/adr/0012-implementation-agents-do-not-judge-their-own-work.md)).
An Implementation Agent is given `request-review`, `comment`, `context`, `finding list`
and `record`; the server stays closed to verdicts rather than listing every read. From an
Implementation Assignment, `assignment outcome` (every disposition),
`check assess`, `check invalidate`, `finding raise` and `finding mutate` are rejected
with `implementation-outcome-forbidden` and change nothing. The application layer
enforces this, so RPC, CLI and in-process callers get the same rejection; the
`assignmentInstructions` read returns the Forge-owned command contract, never the pinned
profile body. Review Checks keep
`pass/complete`, `fail/handback`, `fail/human-input` and `fail/interrupted` under the
rules below. After a handback, the next explicit dispatch launches a fresh Implementation
Assignment whose minimal bootstrap lists every open Finding. Interruption of an Implementation attempt arises only
from safe retirement without an outcome.

A Review Request reports the observed clean HEAD, which may be a new output commit in
the same Repository. Reviews
must assess their bound output evidence and must not modify deliverables. Forge
observes the actual clean checkout at outcome acceptance and again after retirement
before selecting another Check. Implementation input A and authorized output B
remain distinct; every review binds B. A clean checkout may be ahead of its
upstream: removal safety is not the same as evidence freshness.

Dirty/missing/invalid checkouts or unexpected review/handoff commits invalidate
current Assessments and outstanding attempts, advance freshness, and retain a
diagnostic Dispatch Hold. No changes are committed, discarded, reset or cleaned.
Investigate the retained checkout and explicitly resume dispatch after repair.
Unexpected observed commits are not automatically selected as trusted input. For
interrupted Implementation work, use explicit [retained-work authorization](assignment-recovery.md#authorize-retained-implementation-work-for-salvage)
after safe retirement; hold clearance alone cannot adopt unexplained work.
Description edits also advance freshness, even at the same commit; replacement
returns to Implementation only after old ownership/resources are safely retired.
Historical Assessments and Findings remain, but invalidated passes never revive.
A false output commit claim is rejected without publishing an Assessment.

### Nudges for idle Check-bound Agents

**Forge sends no Nudges.** This section explains the counters, prompt intents and holds
that earlier Forge Revisions recorded; the code it describes has no production caller.

When a live Agent bound to any Check of a Task ended a turn without finishing its Agent
Assignment, reconciliation sent exactly one **Nudge** to the same live Herdr session. Every
open Check-bound Assignment was a candidate. The role came from Check position: the Task's
first Check was Implementation, finished by a Review Request, and any later Check (Review
Implementation, Review Coding Standards, Publication, or a later template Check) was a review
Check, finished only when Forge accepted its verdict. There was no allowlist by Check name.
Nudge evaluation read Herdr `completion_seq` from `agent.get` (still earlier Forge versions
ignored it) and sent one Nudge when all of these held:

- the Agent was observed `idle` or `done` and `completion_seq` was greater than the last
  nudged value for that Assignment (one Nudge per finished turn; the same turn observed
  again sent nothing). `working`, `blocked`, `unknown`, an absent sequence or an
  absent Agent never nudged;
- the Assignment was past bootstrap (its context was read);
- the bound attempt had accepted no outcome (a Review Request, an accepted verdict or any
  other accepted outcome meant the Assignment was being retired). A submitted but rejected
  outcome was not accepted, so the Agent was still nudged;
- the Task had no Dispatch Hold.

The Implementation Nudge text was fixed Forge text that named the Managed Worktree, stated that the
Assignment had no time, capacity or attempt limit and continued across as many turns as
needed, told the Agent to continue and commit as it went (a commit was not a stopping
point), to run `forge assignment request-review` only when the Task and every open Finding
were met, and defined a blocker as only a missing prerequisite or a human decision (the
size of the work was never one), to be explained with `forge assignment comment` before
ending the turn. Every Implementation Nudge carried this text. It did not
repeat the Task body and ended with the state line `No new commit since the last nudge: N
of 3.`, where N counted consecutive Nudges (including that one) after which the observed
HEAD had not moved. The baseline HEAD was the attempt's input commit for the first
Nudge and the HEAD observed at the previous Nudge afterwards; a new commit reset N to 0.
Per-Assignment counters (last nudged `completion_seq`, total Nudges, consecutive no-commit
Nudges, last HEAD) started at zero for each new Assignment.

The review Nudge text was separate fixed Forge text. It named the Check and the Managed
Worktree and told the Agent to finish the review and submit its verdict with
`forge assignment outcome --file <json>` (`pass`/`complete`, `fail`/`handback` with blocking
Findings, or `fail`/`human-input` naming the concrete blocker), and not to commit or run
`forge assignment request-review`. It did not offer `interrupted`, did not repeat the Task body and ended
with the state line `Nudges without a verdict: N of 3.` A review Check ignored HEAD: every
review Nudge counted as no progress, so N was simply the number of consecutive Nudges
(including that one). The `consecutive_no_commit` counter held that count for review
Assignments.

Nudges were bounded per Assignment. When the Agent next finished a turn and a further Nudge
would have been a fourth consecutive no-progress Nudge, or a twenty-first Nudge overall, Forge sent
nothing and placed a Dispatch Hold that named the limit reached (consecutive-no-commit,
no-verdict for a review Check, or total), referenced the Task's latest comment that Forge did not write (a blocked Agent was
expected to explain itself with `forge assignment comment` before going idle) and added the
same text as an `agent-dispatch` comment. The Assignment stayed open, kept its capacity and
the Agent was not retired.

Delivery was durable and never retried. Before any provider call Forge recorded a prompt
intent keyed by Assignment and prompt sequence, then re-read the Agent and verified its
pinned Workspace, tab, pane and terminal identity (the terminal was pinned at launch; an
Assignment launched before that kept the remaining checks) and that it was still `idle` or
`done` at the same `completion_seq`, and only then called `agent.prompt`. If the Agent
had moved on in that window nothing was sent, the intent was forgotten and the next finished
turn was nudged. Any other failure (timeout, lost response, malformed or foreign response,
identity mismatch) recorded **Prompt Delivery Uncertainty**: the intent was settled as
uncertain, the prompt still counted as spent, a Dispatch Hold with a comment on the Task
was placed, and that prompt was never resent. The Assignment and its Agent stayed
open.

These commands still handle a hold left that way. Inspect the pane first.
`forge dispatcher resume <task>` clears
the hold and restarts the Assignment's Nudge counters at zero. A nonblank explanation is
refused with `resume-explanation-unsupported` and changes nothing, because Forge no longer
delivers text to Agents. `forge task unstick --retire-working --agent-gone` retires the held Agent and
counts an interruption as for any retirement. Prompt sequences keep counting across a
resume; they are not reset with the counters.

### Absent Agents of Check-bound Assignments

**Forge no longer looks for lost Agents.** Check Herdr yourself and retire a lost Agent.
The rest explains closures and holds that earlier Forge Revisions recorded.

The scan that evaluated Nudges also checked liveness. When Herdr reported the Agent `Absent` (the agent name
was gone, for example after a reboot), Forge placed a Dispatch Hold on the Task naming the
Assignment (an existing hold kept its reason), retired the Assignment's Herdr resources,
and closed it as lost. It never relaunched automatically, because the worktree might hold
unreported work; follow [retained-work recovery](assignment-recovery.md#lost-agent-holds).
If retirement failed the Assignment stayed open and the hold stood.
`unknown`, `working`, `blocked`, `idle` and `done` observations changed nothing, and an
Assignment still launching was never judged this way.

### Retained-work recovery RPC

Operator RPC `record.recoverRetainedWork` takes selected Workspace and
`{record, recovery: {source_assignment, generation, evidence, actor, message,
confirm_old_agent_cannot_act, confirm_resources_safe}}`. It authorizes clean or content-bound dirty/staged/untracked
retained interrupted Implementation work after verified retirement, without a Check
pass or automatic launch. `WorkState.recoveries` defaults empty and
`Attempt.recovery` defaults null for historical stored JSON. Strict older clients
must upgrade with the server; the Assignment capability surface has no recovery
operation. Recovery context adds default-null `retained_state` with a SHA-256
fingerprint for dirty salvage; this is not a Check pass. Schema 19 prevents
older dispatchers ignoring corrected identity and extended-index binding. Historical v1 dirty authorizations fail closed rather than
silently gaining new authority; see [state upgrade limitations](state-upgrades.md).
See the recovery runbook for the public CLI, safety assertions and
separate resume.

A failed substantive review submits `"disposition": "handback"` with its Findings.
Acceptance atomically records the failure and Findings, invalidates Implementation
and every review, and advances freshness even if the commit is unchanged. After
safe retirement, remediation starts at the reviewed commit and reruns all original
Checks in order, with their unchanged pinned profiles. Implementation may propose
fixes but cannot verify reviewer Findings; each originating Check verifies its own.
A passing review that leaves its own blocking Findings unresolved is rejected
without partial effects.

Reviewer-owned blockers let remediation and review proceed without creating
a new hold. Unlinked blocking Findings stop them: explicitly assign a
same-Task review verification owner and clear the diagnostic hold. Merely clearing
the hold without assigning an owner cannot authorize another attempt. If every
Check passes but blockers remain, acceptance retains a diagnostic hold, never Done.
Existing holds are never automatically cleared, including after verified resolution.
Manual outcome execution retains its explicit operator-clearance policy.

A Review Request or review outcome records evidence and outcomes,
not provider retirement or permission for another live attempt. Handoff atomically
revokes the old capability and retains a `check-handoff` resource blocker before
provider cleanup. Failed or uncertain cleanup retains capacity across restart;
an adapter's successful response cannot clear other retained resources. Successful
Herdr provisioning reconciles its `provision-intent` uncertainty marker only after
allocation and launch responses succeed and all resource identities are retained.
The one-shot marker row remains, preventing another allocation. Lost responses or
persistence failures retain uncertainty for explicit recovery; a restart does not
infer that an old unresolved marker represented successful provisioning. Known
provider resources still reserve capacity until verified retirement. Holds,
dependencies, mode, capacity, worktree safety and provider prerequisites are
rechecked before the next claim. After an authenticated interrupted review, an
explicit dispatch retries the same Check at the same freshness and evidence only after confirmed retirement and
complete resource reconciliation. It publishes no Assessment or Finding and does not
invalidate earlier passes. An attempt retired explicitly before submitting a result
can likewise retry only after its durable operator-retirement marker and all other
resources are reconciled, and the operator clears the retirement hold. Closure,
missing acknowledgement, absent provider resources or a lost launch response alone
never authorize replacement. A review handback restarts at Implementation under the
bounded remediation/no-progress policy; an Implementation attempt retired without a
Review Request retries only Implementation as an interruption.
The final passing outcome leaves the Task In Progress, and nothing completes it
automatically: [finish it by hand](#explicit-dispatch-without-a-watcher). The internal
completion gate, which nothing calls, confirms agent retirement and all retained
resources, then observes the clean active Managed Worktree again. A separate writer transaction rechecks Dispatched eligibility,
current evidence/freshness, every current Check's matching Assignment-attributed
pass and confirmed retirement, no open attempt, no blocking Findings or Dispatch
Hold (including bounded-progress holds), and satisfied dependencies before recording
Done. Dependency changes after the final review still block completion. Concurrent
scans record Done only once. Failed gates preserve safety state and history; they
never force-clear a hold, commit/discard changes, or remove the Managed Worktree.

Explicit operator completion of a Dispatched Task remains forbidden. Safely changing
Execution Mode requires confirmed retirement/resource reconciliation, nonblank
attribution and recorded history. Switching to Manual then closes a leftover open
attempt; switching to Dispatched refuses one. The change invalidates
current Assessments but retains Findings, historical outcomes, holds and progress counters. Manual Tasks
still support explicit human completion under their Check/Finding, dependency and
ownership gates, without requiring a Managed Worktree. Exact outcome replay
returns its original result (including after closure/restart when the original
credential remains available); this replay-only path does not restore closed
Assignment reads or mutation authority. Conflicting, stale and cross-owner submissions have
no partial effects. Closed capabilities remain revoked.

## Bounded progress and operator intervention

Check-driven dispatch permits **two retries per interrupted Check**, each an explicit dispatch
(three interrupted attempts total) and **three remediation cycles per Task run**.
A Check's successful outcome resets its interruption count. Explicit operator
`resume` resets interruption counts for all Checks on that Task and clears its
Dispatch Hold atomically. Success of a different Check, restarting, changing modes,
redispatching or resetting remediation does not renew interruption allowance.
An explicitly retired, current attempt with no outcome consumes the same interruption
allowance once retirement and every retained resource are reconciled.
Remediation cycles arise only from review handbacks, not from Implementation outcomes,
which no longer exist.

Each handback records a cycle baseline. At the next
review handback or final passing review, unchanged deliverable
evidence with no newly verified Finding resolution is **no progress**. Verified
resolution of an overlooked fix counts even at the same commit. Earlier review
passes and new Findings alone do not establish progress. Exhaustion/no progress
retains an operator-cleared Dispatch Hold, never Done. `resume` renews interrupted
retry allowance, but cannot bypass exhausted remediation or no-progress state:
the next acceptance reestablishes that diagnostic hold until remediation is
explicitly reset. Existing safety holds are not overwritten.

Review Agents may submit `disposition: "human-input"` with `verdict: "fail"` and an
explanation, without Findings or verifications (an Implementation Agent that is blocked
explains itself with `assignment comment` instead). This creates a human-input hold
and no substantive Assessment or handback; retirement/resource gates still apply.
The operator must intervene and explicitly resume. `interrupted` likewise creates
no Assessment, Finding or substantive handback.

New `interrupted` submissions must repeat the attempt's bound input evidence.
Changed evidence is rejected as `interrupted-evidence-changed` before acceptance,
interruption counters, Assessments, Findings, or work-input/hold changes. The
checkout (including committed, tracked and untracked work) is preserved. Genuinely
interrupted retained work requires the operator to use the separate retained-work
recovery operation after verified retirement. Preserve the checkout rather than
resetting, discarding changes, or reporting completion merely to hand off work. This does not
change `human-input` semantics.

Exact replay of a previously accepted outcome, including a historical changed-evidence
interruption, still returns the original durable result after authorization;
conflicting retries remain rejected. No historical outcome is rewritten. This is
an intentional tightening of new-submission validation, with an additive structured
RPC error category (`error.data`) and redacted CLI guidance on stderr (no successful
JSON on rejection).

Inspect counters, the pending baseline, verified-resolution count, stop reason and
latest 20 recorded resets using `forge record check work <task> --json` (the
`progress` object in WorkState). All reset audit rows remain durably stored.
After investigation and safe retirement/resource reconciliation, authorize a new
remediation budget explicitly:

```sh
forge dispatcher reset-remediation 42 --actor operator --message 'Investigated; authorize further remediation' --json
forge dispatcher resume 42
```

The trusted operator RPC is `agentDispatch.resetRemediation` (`id`, `actor`,
`message`); it is not an Assignment capability operation. Nonblank attribution is
required and retained atomically with the reset. Reset clears only remediation
cycles, pending baseline and no-progress/exhaustion state. It never clears a
Dispatch Hold, interrupted retry count, Finding, Assessment, evidence, freshness,
ownership or resource blocker. To recover an exhausted interrupted Check,
investigate interruptions and reconcile retirement/resources, then explicitly
`resume` to renew interrupted retries without Manual handoff. Resume does not
launch an agent, resolve ownership/resources, reset remediation, or erase historical
attempts/outcomes. Redispatch and mode transitions do not reset either budget.

Storage revision 7 requires a fresh store; older attempts cannot safely be given
zero retry/remediation counts. No conversion, inferred backfill or automatic reset
is provided. Safely retire ownership and reconcile resources before any separate
operator-directed store replacement.

## Configure dispatch

The adapter requires Herdr Socket API protocol **22**, schema version **1**, and
an operator-selected existing Herdr Workspace. Each **Forge Workspace** independently
selects a Task profile revision, a Grilling profile revision, and an exclusive
Herdr container identity. Select the Forge Workspace with `--workspace <id>` or
canonical cwd containment; there is no saved default. Qualified `--project
<workspace>/<slug>` also routes configuration/status; conflicting selectors fail.
Outside a registered root, supply an explicit selector. Configure an absolute socket path
then select the profiles and provider identity. The setup below assumes a Forge
Workspace named `personal` is already registered (see [local planning setup](workspaces.md#start-with-local-planning)).
Replace the socket path and Herdr ID with inspected existing values. Managed Worktrees use the fixed
`<forge-workspace-root>/.forge/worktrees/<project-slug>/<record-id>` layout:

```sh
forge dispatcher config set herdr-socket /absolute/path/to/herdr.sock --workspace personal
forge dispatcher config set task-profile 1 --workspace personal
forge dispatcher config set grilling-profile 1 --workspace personal
forge dispatcher config set workspace your-herdr-workspace-id --workspace personal
forge dispatcher config get --workspace personal
forge dispatcher status --workspace personal --json
```

`herdr-socket` is the **daemon-to-Herdr Unix socket**, not the CLI-to-Forge
RPC URL. CLI endpoint resolution remains unchanged: `--server-url` overrides
`FORGE_SERVER_URL`; without either override, Forgeup resolves the Active Forge
Revision and its Managed Daemon. The CLI never connects directly to Herdr.

Relative socket paths are rejected. Herdr identity is an explicit argument;
`HERDR_WORKSPACE_ID` is not used. The socket is **daemon-owned**; profile selections
and Herdr binding are **Workspace-owned**; capacity and setup hooks remain
**Project-owned**. `config get [key]` reports effective values, ownership and
default/override provenance without contacting Herdr. The effective acknowledgement
timeout belongs to the Assignment's immutable profile (the Task Check pin), not an
independent Workspace setting. Workspace selection/timeout changes never alter
existing Check pins or Assignments. `profile [--kind task|grilling]` inspects that Workspace's selected
revision. Profile selections and binding start unset; both selections are required,
even when dispatching only one Record Type.

Use `config unset <key>` explicitly; a setter missing its value fails rather than
clearing it. Binding changes/removal are rejected while that Workspace has live
Assignments or retained resources, including closed uncertain attempts. Socket
changes apply the same guard **daemon-wide**. A safe socket change invalidates every
Workspace's provider verification: repeat `config set workspace <bound-id>` in
each Workspace to verify it against the new endpoint. These operations never
retire Agents or delete a provider container; inspect `assignment-info` and follow
safe recovery before retrying.

`dispatcher status` separates **configured** (both supported profile selections
and a binding) from **dispatchable now**. It reports actionable missing/invalid
profile, missing binding, unreachable provider, missing provider identity and
unverifiable/stale binding blockers. Status probes Herdr; local configuration reads,
registration, Records, planning and workflow `ready` remain usable during outages.
Forge revalidates availability and exact identity before provisioning; provider
outages block new claims/launches without consuming Task retries.

Forge retains the exact provider identity in each Assignment. It never creates,
adopts by label, replaces or deletes a Herdr Workspace. A missing or unverifiable
identity blocks dispatch. Forge creates an unfocused dedicated tab and uses its
initial pane per Assignment. Forge explicitly supplies cwd: Task tabs run in their
bound Managed Worktree, never the Project root; Grilling tabs run at the owning
Forge Workspace root, with applicable Project references and canonical paths in
their initial instructions. Neither launch inherits Herdr's cwd policy or the
focused pane's directory, nor requires a matching Herdr filesystem root. Other
Herdr tabs and global cwd configuration remain operator-owned and unchanged.
No Herdr plugin or upstream change is required. See [the workspace ownership decision](../crates/docs/adr/0008-operator-selected-dispatch-workspaces.md).

## Capacity and selection

The remaining examples assume cwd is inside the intended Forge Workspace; add
`--workspace <id>` outside it, or use a qualified Project reference where accepted.
Workspace routing is not authentication or OS/process isolation.

Forge never selects a Task: `dispatch` names it. Before a new checkout, dispatch checks lifecycle, dependencies, holds,
ownership/resources, capacity, provider readiness and the next Check pin. It then
prepares `feat/forge-<task-id>` in a Task Managed Worktree, using the immutable Base
Commit. Non-stacked Tasks capture it from Project HEAD when opened; explicit
[Task stacks](stacks.md) resolve and pin it from their Base Branch during
preparation, with predecessor publication verification. The guarded
writer transaction rechecks mutable gates and atomically reserves the Check
attempt, pinned-profile Assignment and capacity before provider launch. Concurrent
requests cannot create a second live attempt. A race may leave a safely retained
checkout without an Assignment; preparation never resets or deletes it. Failed
preparation preserves its claim/evidence and hold for explicit repair.

Each Project defaults to capacity **1**. Set an override from 1 through 1024, or
explicitly unset it to restore the default. Capacity operations require `--project`:

```sh
forge dispatcher config set project-limit 2 --project alpha
forge dispatcher config get project-limit --project alpha
forge dispatcher config get --project alpha
forge dispatcher config unset project-limit --project alpha
forge dispatcher profile
```

Profiles include seeded revisions, registered immutable revisions and Task timeout
revisions. Author, preview and register a Markdown profile beneath the Forge
Workspace's `.agents/profiles/` directory as described in
[Agent Profile policy](agent-profile-policy.md); registration atomically selects the
new revision for that Workspace and Record Type.
`task-profile` and `grilling-profile` select revisions independently per Workspace
and Record Type; unknown revisions are rejected. Registration selects only the
revision it creates; there is no ongoing latest-revision tracking. Workspace Task selection supplies authoring/lifecycle defaults and
configuration readiness, **not live Task attempt routing**. Configure each Project's
[Check Template](records.md#project-check-templates) with registered Task profile
revisions **before opening Tasks**. Every attempt, retry and remediation uses its
Check's copied revision; template or Workspace changes never rebind existing
Checks. The default profile-less baseline is usable for Manual work, not dispatch.
Missing/unusable pins return `invalid-check-profile`; restore prerequisites or
safely choose Manual, never fallback or rebind. Grilling dispatch uses the selected
Workspace Grilling revision. Existing Assignments and recovery retain their bound
revision and provider identity when selections change.

## Explicit Record dispatch

To launch one eligible Task or one ready interactive Grilling, use:

```sh
forge dispatcher dispatch <record-id>
forge dispatcher dispatch <record-id> --json
```

Dispatch attempts only the requested Record. It checks readiness, single-Project eligibility, dependencies,
Project capacity, Dispatch Holds, assignment uniqueness, and retained-resource
safety. Tasks use their Managed Worktrees; Grillings launch interactively without
a Managed Worktree, and use authenticated Assignment bootstrap.
Grillings may span multiple Projects within their Workspace; each scoped Project
must have capacity, and the Assignment reserves capacity in each, including while
a closed Assignment retains resources. Projectless Records remain planning-only
and are not dispatchable. Specs, Wayfinders, and generic Records are unsupported.

Repeated or concurrent requests return the existing open Assignment, reporting
`already assigned` (JSON: `already_assigned: true`) without another Agent launch
or capacity reservation. A closed Assignment with unresolved resources blocks
replacement. Explicit dispatch is not a recovery override: follow the
[recovery runbook](assignment-recovery.md) before retrying.

## Launch and acknowledgement

Forge persists a one-shot launch intent and acknowledgement deadline before
launching Pi. Pi starts without a positional prompt. Forge pins the returned
terminal identity and waits for the named Pi at the exact Workspace/tab/pane tuple
to become interactively ready with startup no longer pending, then sends the short
trusted bootstrap once through `agent.prompt`. Passing a prompt to Pi at startup
can keep Herdr's launch pending until its deadline, losing the name during a long
first turn. A successful `agent.start` response alone is not readiness.

The same durable one-shot intents cover start and bootstrap delivery: a timeout,
identity change or lost response retains resources and never retries the prompt or
launch. Successful provisioning reconciles its uncertainty marker only after the
bootstrap admission response validates the same identity. Launch arguments contain
the profile model, not rendered Task instructions or capability secrets. The
capability is delivered through an owner-only secret file outside the Agent Workspace.

Agents use `forge assignment bootstrap` with their delivered environment;
credentials are never supplied as command arguments. The authenticated bootstrap
route acknowledges and starts the assigned Record, then fetches trusted context
before returning separately labelled behavior for both Tasks and Grillings.
Acknowledgement makes the Assignment Working; it does not itself
start the Record. If bootstrap fails or is uncertain, the agent must not begin
work. Failed instruction retrieval also stops
bootstrap without permitting implementation.

The acknowledgement timeout defaults to **300000 ms**, separately from startup
timeout. Inspect the profile or create a timeout revision explicitly:

```sh
forge dispatcher profile
forge dispatcher config get acknowledgement-timeout-ms
forge dispatcher config set acknowledgement-timeout-ms 42000
forge dispatcher config unset acknowledgement-timeout-ms
```

Reads report effective values and default/override provenance. Timeout set and
unset create immutable Agent Profile revisions for future Assignments only;
existing Assignments retain their bound profiles. Unset restores **300000 ms**.

A missed deadline is not detected: nothing enforces it, and the Assignment stays open
until the operator retires it. An interrupted uncertain launch retains the Assignment,
evidence, and capacity with a Dispatch Hold. For a Check-bound Task Assignment
the hold is placed at once when provisioning fails (an explicit Herdr error, a
lost response, or a failure before the launch intent such as the probe, Workspace
verification or `tab.create`). It writes an
`agent-dispatch` comment with the cause and the recovery runbook, only when the
Task has no Dispatch Hold yet. Forge never retries such a launch: it may have been
partly delivered (Prompt Delivery Uncertainty). The cause is Herdr's error code in
the form `Herdr <method>: <code>` when it is a bare identifier, otherwise
`details withheld`; Herdr's error message is never recorded. Pre-upgrade Provisioning Assignments
without a deadline are uncertain, not automatically relaunched. Late
acknowledgement may still let the existing agent start, without clearing the hold.
**Do not infer agent absence or launch a replacement to bypass a hold.**

## Profile preflight and drift

Before a new claim, Forge checks the selected revision's direct inputs, supported
provider/profile, selected MCP configuration and neighboring CLI. A redacted
configuration blocker names the reason (for example `selected direct input drifted:
<skill name>`) and is distinct from a Dispatch Hold; repair the inputs or
explicitly select a supported revision and recheck status. Repair does not clear
an unrelated hold. A final direct-input check before launch can fail after
allocation; retain the resources and follow the recovery runbook. Existing
Assignment actions and recovery do not depend on source files remaining available.

Pi flags configure resource loading, but do not attest runtime identity or closed
execution. Selected MCP servers are currently unsupported; native reload is not
guarded. See [policy limits and runtime verification](agent-profile-policy.md#limits-and-verification).

## Ownership and authorization

Forge persists resource identities and revalidates them before destructive
requests. It never adopts lookalike resources. Missing or conflicting identities
are diagnostics, not permission to delete user resources.

An open Assignment Capability grants only bounded Assignment Context reads and
permitted actions for its bound work. The daemon is the authorization gateway;
closed, replaced, abandoned, or revoked Assignments immediately lose access.
Redacted authorization audits retain neither capability secrets nor Comment
bodies. The operator RPC surface remains trusted and unauthenticated; restrict
access to trusted clients. Capabilities do not protect against hostile processes
running as the same OS user.

Pi admission, idle, done, or blocked provider states never complete a Task.
Herdr reports `idle` and `done` as "ready for input"; `done` only adds that the
completed turn has not been seen. Forge treats both as a finished turn: the
Assignment stays open and its Herdr resources are not retired. The daemon subscribes to
no Herdr events and opens no connection on its own, so a stored Assignment state is the
last one recorded, not a current observation. Task completion requires an explicit
authorized Forge action.

## Investigation and recovery

Start with retained evidence:

```sh
forge dispatcher assignment-info <assignment-id>
forge dispatcher status --project <slug>
forge worktree info <task-id>
forge worktree doctor
```

Follow the ordered [assignment recovery runbook](assignment-recovery.md) before
retirement, unknown-resource resolution, or `resume`. Clearing a hold does not
prove agent absence or authorize replacement. Revocation does not prove process
death or undo external actions. Closed Assignments can still reserve capacity.

Forge does not reset, rebase, delete, recreate, or automatically repair
dispatcher-created branches/worktrees. Failed setup hooks, branch collisions,
unavailable bases, invalid checkouts, and provider/workspace failures retain
diagnostics for investigation. A failed or unacknowledged Check-bound Task
launch holds the Task immediately and stays open (it is not closed or retried);
every launch failure is treated as uncertain and requires the conservative
recovery runbook.

Back up existing evidence before upgrades. Owned development schemas can evolve;
pre-Workspace unowned data requires a new store, not legacy import or implicit
adoption. Forge does not adopt legacy workspace/worktree state. Automated Git
cleanup/repair, unknown-resource adoption/replacement, general cancellation beyond
retirement, and automatic shared-workspace conflict resolution are not provided.
Integration and release decisions remain explicit workflow actions.
