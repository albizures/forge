# Workspace-owned Records

Record commands use the selected Forgeup Revision, or an explicit
[endpoint override](development.md#run-a-manual-daemon). Add `--json` for structured
output. See [Project registration and selection](projects.md) for canonical roots,
nested Projects, Workspace-local slugs and qualified Project references.

## Select a Workspace

Every Record belongs to exactly one Forge Workspace. Select it with `--workspace`,
a qualified Project selector, or canonical client cwd containment, in that order.
Explicit selectors must agree; an explicit selector overrides cwd. There is no
saved default. Bare Record IDs do not select a Workspace.

```sh
forge record list --workspace personal --json
forge spec open --body 'Deliver the capability' --project personal/api
forge record show 42 --workspace personal --json
```

Outside all registered roots, supply a Workspace or qualified Project selector.
A list without a Project filter includes only the selected Workspace, not just
the containing Project. Empty Project scope means work within the Workspace but
outside any particular Project, never daemon-wide work. Identical Project slugs
in different Workspaces do not mix records or relationships.

Workspace selection is trusted-operator routing, not authentication or process
isolation. Assignment capabilities retain their separate authorization rules.

## Inspect Task activity

`forge record show ID` and `forge record list` display Task lifecycle separately
from persisted Assignment activity, Dispatch Holds and current Checks. A closed
Assignment can retain historical `working` state: it is not an active worker.
An unacknowledged launch or retained resource is not proof of agent absence.
Human-input holds require investigation and explicit intervention, not automatic
resume. The output links to Assignment inspection for deeper recovery evidence.

Structured Record responses add an optional `activity` object on Task show/list:
`state`, `assignment_id`, `historical_assignment_state`, `closed_at_millis`,
`acknowledged_at_millis`, `retained_resources`, `dispatch_hold`, and `stack`.
States are `absent`, `closed`, `provisioning`, `working`, `idle`, `blocked`,
`unknown`, or `retained-resources`. Closure overrides historical state; resources
retained by any attempt prevent claiming safe absence. `checks` contains current
Check summaries on both Task show and list; null verdict means pending. Remaining
Checks are those without a current Pass. Other Record/mutation responses may omit
`activity`; missing activity means not inspected, not no assignment.

`stack`, when present, reports predecessor ID, expected prepared input commit,
verified predecessor commit and any evidence problem. These are persisted facts,
not a new Git/hosting verification. Inspection is read-only: no provider calls,
reconciliation, launches, hold clearing or resource retirement. Activity, hold,
resource count and lineage share a storage read snapshot; lifecycle and Checks
are separate reads, so the complete response is not an atomic execution snapshot.
Profiles, capabilities and provider resource identities are not embedded.

This is an additive wire change. Clients reading new responses must tolerate the
new member; older responses without it still decode. Old clients that reject
unknown fields need a matching CLI revision.

## Open work

A Record has a nonblank Markdown body, an opaque numeric ID, immutable Workspace,
Record Type and Project Scope. Creation accepts `--body -` for stdin.

```sh
forge record open --body 'Cross-project investigation' --project api --project web
forge record open --body 'Workspace research' --no-projects --workspace personal
forge spec open --body 'Deliver the capability' --project api
forge task open --body 'Projectless research' --workspace personal
forge task under-spec --body 'Implement the capability' --spec 42 --workspace personal
forge initiative open --body 'Coordinate delivery' --project api --project web
forge wayfinder open --body 'Discover the route' --workspace personal
forge task under-wayfinder --body 'Explore options' --wayfinder 43 --workspace personal
forge grilling open --body 'Choose the route' --wayfinder 43 --workspace personal
```

- Generic Records accept repeatable Projects or explicit `--no-projects`.
- Specs require exactly one Project; Spec Tasks inherit its scope and parentage.
- Standalone Tasks may have zero or one Project.
- Wayfinders and Initiatives may have zero or more Projects in one Workspace.
- A Task under a Project-scoped Wayfinder selects one of its Projects (inferred
  when there is only one). A Projectless Wayfinder's Task remains Projectless.
- Grillings inherit the Wayfinder's entire scope or select a nonempty subset;
  Projectless Wayfinder children inherit empty scope.
- Describe research, prototype, and review deliverables in the Task body; they are not separate execution categories.

## Explicit Execution Mode

Every Record stores `execution_mode` independently of its type, lifecycle and
profiles. Every new Record is `manual`, including Project-scoped Tasks opened
standalone or under a Spec or Wayfinder; existing Records keep their stored mode.
Missing Assignments never imply Manual.
Other types' metadata does not authorize unsupported execution; Grilling's
existing explicit Assignment workflow remains separate from Task mode gates.

Ordinary operator start of a Dispatched Task returns `dispatched-start-forbidden`,
which names `forge record execution-mode`.
Select Manual explicitly before starting such a Task without agents:

```sh
forge record execution-mode 44 manual --expected dispatched \
  --actor human --message 'Deliver and verify manually' --workspace personal
forge record start 44 --workspace personal
```

`record_executionModeSet` exposes the same selected-scope RPC contract with
`id`, `expected`, `mode`, `actor` and `message`. Only `manual` and `dispatched`
are accepted. Inspection includes the mode; Update Logs retain both modes,
attribution and explanation. A stale expected mode rejects without writes.
Starting never changes mode, and Done Records cannot change it.

Changes require safe ownership: confirm Assignment retirement, and reconcile retained
or uncertain resources. Once ownership is safe, switching a Dispatched Task to Manual
closes an open attempt left by a lost or retired Assignment, in the same transaction
and with the given actor and explanation. Switching to Dispatched refuses an open
attempt with `attempt-active`: close or explicitly invalidate it first. Active, idle,
blocked and uncertain ownership all reject with `execution-mode-unsafe-ownership`;
silence is not retirement. Switching to
Dispatched validates **every immutable pinned Check profile**, including external
prerequisites, without selecting an adapter or substituting profiles. Missing or
unusable bindings return `invalid-check-profile` identifying the Check. Restore
prerequisites or remain Manual; profile-less Manual Checks need no launch setup.

Successful changes invalidate current Assessments and advance existing work
freshness without deleting history, Findings, holds, Assignment resources or
retry counters. A pristine Task has no attempt or work to invalidate. No-op
selections do not rewrite history. Neither mode selection nor a passing outcome
clears a hold.

Manual Tasks reject explicit dispatch with `manual-dispatch-forbidden` and are
excluded from automatic scheduling. A Dispatched Projectless Task is ineligible
with `dispatch-requires-project`; Dispatched metadata cannot supply a Project.
Eligible Task dispatch now advances immutable ordered Checks with their pinned
profiles, after the verified rollout gates. See [dispatch operations](dispatch.md)
for prerequisites, bounded progress and the separate final completion gate.
It never silently falls back to Manual.

## Relationships and lifecycle

```sh
forge record relate 44 --kind waits-for --to 45 --workspace personal
forge record relate 44 --kind generated-by --to 41 --workspace personal
forge record relate 42 --kind initiative --to 40 --workspace personal
forge record unrelate 42 --kind initiative --to 40 --workspace personal
forge record start 44 --workspace personal
forge record done 44 --resolution 'Implemented and verified' --workspace personal
```

Relationships cannot cross Workspaces: this includes parentage, dependencies,
provenance and Initiative membership. Mixed-Workspace Project scopes and failed
creation-time provenance leave no partial Records, relationships or update logs.

Typed parentage is chosen at creation and cannot be changed with generic
relationship commands. Generic Records may form nested `child-of` hierarchies;
a Generic child may attach to a Generic or Task parent with identical scope.
A child has at most one parent and cycles are forbidden.

`waits-for` points from blocked Record to prerequisite. Same-type Tasks or Specs
may wait for each other, including cross-Project and Projectless cases; a Task may
also wait for a Grilling containing its Project (or both may be Projectless).
Both canonical prerequisite kinds require completion and participate in one cycle
check. Adding either kind requires the dependent Task to be Open.
`generated-by` is provenance, independent of lifecycle ordering; it may cross
Project scopes within one Workspace. Opening commands accept
repeatable `--generated-by`; corrections require the generated Record to be Open.

To require completion without inheriting a prerequisite's repository result,
create a Waits-For Relationship:

```sh
forge record relate 44 --kind waits-for --to 45 --workspace personal
forge record show 44 --workspace personal --json
forge record unrelate 44 --kind waits-for --to 45 --workspace personal
```

Use `builds-on` when a Task also inherits its prerequisite's verified repository
result. Both endpoints must be Tasks in one Project; the relationship alone selects
the immediate Stack Predecessor. Each Task has at most one predecessor and one
successor. Configure repository, remote and starting branch on the root only; see
[Task stacks](stacks.md). Review-only Tasks may inherit and verify unchanged output.

Inspection reports `waits-for` or `builds-on` in `kind`, in human and JSON output,
including Assignment-visible Record reads. The old `ordering_only` wire field is
removed. Removal must name the actual kind. A pair cannot carry both kinds;
replace intent explicitly by removing and recreating the relationship while
lifecycle restrictions permit. Shared parentage, Task prose and file edits never
infer intent. Neither declaration nor prerequisite completion authorizes dispatch.

Legacy `depends-on`, `ordering-only-depends-on` and `task stack after` declarations
are rejected, not aliases. Choose completion-only `waits-for` or code-inheriting
`builds-on`. Historical audit entries retain their original terminology. Existing
state requires the explicit validated [upgrade workflow](state-upgrades.md), not
reissuing declarations against live old state. This is an intentional CLI/RPC
compatibility break: update clients to declare and inspect canonical `kind`, rather
than relying on legacy aliases or the removed flag. It does not change daemon
Management Protocol 1 or offline upgrade interface 2.

Starting a Spec validates its persisted initial Task plan in the same transaction
as its Open → In Progress transition. Builds-On chains require complete root
configuration and valid inheritance; same-Spec Waits-For Relationships require no
Stack ancestry or publication configuration. Independent Tasks, independent derived
Stacks with Waits-For coordination, and direct waits on transitive ancestors remain
supported; Forge does not merge multiple code branches. Configured members must retain compatible Publication
Checks and dispatched profiles. Invalid plans remain Open without transition history.

Open Specs permit incomplete intermediate plans. Once a Spec starts, ordinary
child Task creation, prerequisite addition/removal, and root reconfiguration are
rejected transactionally. Comments and otherwise permitted Body edits remain available. Preparation and existing explicit
ownership/evidence recovery operations are not structural replanning; they do not
grant permission to rewrite a started plan. This initial product limitation does
not make Spec plans inherently immutable. See
[the Spec-start decision](../crates/docs/adr/0009-spec-start-gates-initial-plan-execution.md).

Spec child Tasks execute only while their parent is In Progress. Manual start,
Manual attempt begin, Assignment-bound start, automatic/explicit claims and
Check-bound dispatch revalidate the persisted plan at authorization, including
upgraded In Progress plans. An Open parent reports `spec-execution-blocked`; missing
required inheritance reports Task/prerequisite identities with `invalid-spec-plan`.
Configured Stack execution also rechecks the pinned Base Commit and verified
predecessor lineage; an initial attempt must bind the exact Stack input commit.
Standalone Tasks and Wayfinder children have no Spec-parent gate. Planning and
read-only operations remain available. See [safe recovery](assignment-recovery.md#spec-parent-and-inheritance-rejections)
for retained legacy checkouts; changing lifecycle alone does not repair a plan.

A Spec or Wayfinder may belong to one Initiative. Membership is non-hierarchical,
independent of lifecycle, and explicitly detachable; it neither reparents Records
nor creates dependencies.

Normal lifecycle remains `open` → `in-progress` → `done`. Direct prerequisites
must be Done before starting, and children must be Done before completing their
parent. Done bodies and completion resolutions are immutable. Records remain
retained rather than deleted. Comments are immutable; `record updates` is the
Forge-authored Update Log. Assignment recovery retains its separate, conservative
[reopen and retirement rules](assignment-recovery.md).

### Explicit operator-forced completion

Establish safety first: inspect Assignment/recovery evidence and close or invalidate
open Manual attempts through existing supported operations. Resolve uncertain
ownership and unsafe retained resources using [Assignment recovery](assignment-recovery.md)
and [Managed Worktrees](worktrees.md), not force. Missing heartbeats are not proof
of retirement; a clean retained historical checkout is not a cleanup target merely
because its Record is obsolete.

If newly eligible work must not launch, use the existing
[dispatch controls](dispatch.md) **before** closure. Completion neither pauses
dispatch nor launches work; ordinary reconciliation remains responsible.

```sh
forge record done 44 --force --resolution 'Superseded by replacement work' --workspace personal --json
```

Force closes only the selected safe Open or In Progress Record, of any type,
without starting it. It requires a nonblank Completion Resolution and bypasses
workflow/completion gates, not active Assignments, open Manual attempts,
unresolved ownership, or unsafe retained resource state. It performs no cleanup,
mode change, hold clearing, assessment rewrite, or child closure. Unmet prerequisites,
unfinished children, pending/failed Checks, blocking Findings, invalid legacy plans,
parent execution gates and missing publication can be bypassed. Their evidence,
dependency links, Stack configuration, profile revisions and Check pins are unchanged.
This is not a new status or replacement relationship.

The operator `record_done` RPC accepts the additive `force` boolean (default
`false`) alongside `id` and `completion_resolution` in its existing selected
Workspace envelope. `forced_completion` in completion and show/list responses
contains the linked Update ID, operator authority attribution, supplied resolution,
and transaction-time `{code, message}` bypassed gates. Readable inspection reports
the same override. Already-Done force replies set `already_done: true` and cannot
rewrite original metadata, label normal completion forced, or append an Update.
Assignment Capability completion and outcome payloads reject override fields:
workers cannot waive their own requirements. `--force` and the required existing
`--resolution` are sufficient explicit authorization; execution is noninteractive,
with no preview, confirmation or second reason flag. The existing operator API's
`operator` attribution is an authority label, not newly authenticated personal identity.

A new forced transition returns `dependency_consequences` with
`newly_eligible_record_ids` and a `warning`; readable output reports the same IDs
(or explicitly none) and warning. These are transaction-time workflow consequences,
not a later readiness inventory. Only Open direct dependents with all prerequisites
Done and valid persisted parent/plan/Stack authorization are reported. Other
prerequisites or an independently blocked plan/Stack can keep a dependent ineligible.
Already-Done replies and read-only inspection omit this operation-only result;
retries do not imply new eligibility changes. This additive response member defaults
to absent when decoding older responses; clients rejecting unknown fields need a
matching revision. Non-forced completion responses omit it and retain normal semantics.

Forced Done satisfies ordinary dependency gates exactly like normal Done. Workflow
eligibility is **not dispatchability**, a launch promise, passing Checks or verified
publication. Provider configuration, Execution Mode, holds and execution safety
remain independent dispatch gates. Stack inheritance still requires its own verified
repository result: forcing a predecessor Done supplies no missing commit or
publication evidence. Normal reconciliation may dispatch newly eligible work without
further confirmation. Closing a parent leaves every child unchanged (and a Spec's
children still require an In Progress parent for execution).

Done is closure, not assessment certification. Completion without force retains all
normal requirements. Already-Done requests preserve the original resolution,
forced/normal distinction and immutable Update Log even if a different explanation
is supplied. This feature does not authorize live Record cleanup, legacy Stack
migration, installation, release activation or rollout.

## Record Checks and Assessments (Tasks only)

Every new Task receives an immutable, required **Implementation** Check in the
same transaction as opening the Task. Its criterion is “The work and deliverables
described by this Task are complete.” This applies to all deliverables, parentage
paths and Projectless Tasks; research, review, and prototype work need not produce code.
Check IDs, names, descriptions and ordering cannot be edited or removed.

```sh
forge record check list 44 --workspace personal --json
forge record check show 44 1 --limit 50 --workspace personal --json
forge record check work 44 --workspace personal --json
forge record check begin 44 --input-file attempt.json --workspace personal --json
forge record check outcome 44 --input-file outcome.json --workspace personal --json
forge record check invalidate 44 1 --assessment 7 --expected-version 3 \
  --actor reviewer --message 'Evidence withdrawn' --workspace personal --json
forge record check show 44 1 --compare-revision aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa \
  --workspace personal --json
```

A human explicitly completes Manual work with `record done`. All immutable Checks
must have a current, evidence-bound `pass` Assessment in their fixed order.
Pending and failed criteria block completion;
`checks-not-passed` reports every blocked Check ID together with unresolved blocking
Finding IDs. Finding-only failures use `completion-blocked`; the durable Dispatch Hold
is retained, never implicitly cleared. Completion rechecks that direct prerequisites
and children are Done, requires In Progress status and Manual mode, and rejects active or
uncertain Assignment ownership, unreconciled retained resources and open attempts.
Idle or absent Assignments are not proof of safe retirement. Dispatched Tasks reject
completion with `dispatched-completion-forbidden`; historical Assignment credentials
cannot bypass these gates or authorize autonomous completion. Completion never
fabricates an Assessment. Assessments and invalidations are frozen once the Task is Done (`record-done`). Other Record
Types are unchanged.

Each immutable Assessment retains its numeric ID, verdict, actor, explanation,
timestamp, attempt ID, generation and immutable evidence. Only its current,
not-invalidated verdict counts. Each accepted outcome atomically adds its Assessment,
activity, Check version, output evidence and `check-assessed` Record Update, and
closes the attempt with a durable replay result. Unsupported unbound `check assess`
and Assignment `check assess` operations return `attempt-required`; they cannot
manufacture passing evidence.

`invalidate` requires the observed Check version and `--assessment` ID. Only the
latest, not-yet-invalidated Assessment may be invalidated (`invalid-transition`
otherwise). It appends attributed invalidation metadata and activity, preserving
the original Assessment payload. Invalidation conservatively invalidates **all**
current Checks, clears output evidence, advances the Task's freshness generation,
and closes outstanding attempts, even at an unchanged commit. An older pass never
revives. These changes, activities and `check-invalidated` updates commit together.
Invalidation accepts attribution, explanation and optional revision/dirty annotations.
Repeating it at the old version is stale; at the current version it is an invalid
transition. `invalidate-work` below also works when there is no current Assessment.

Operators must supply a nonblank `--actor` and exactly one of `--message` or
`--message-file`. Explanations must be nonblank; `--message-file -` reads stdin.
For Check invalidation annotations, optional `--revision` accepts a full 40-hex
commit SHA and `--dirty true|false` distinguishes known from unknown state. Outcomes
instead require the immutable evidence object below. Evidence is caller-attested;
Forge does not fetch artifacts, inspect Git or independently certify their contents.
List/show accept explicit `--compare-revision` (a full SHA). Assessment and invalidation
`comparison` is `matching`, `mismatching` or `unknown`, separate from `dirty`.
Matching is case-insensitive SHA equality within the Task's Project context;
missing evidence, omitted comparison or Projectless context yields unknown.
There is no `--repository` option and no automatic evidence collection or verification.
Comparisons are read-only and never invalidate Assessments or alter completion gates.

List ordering follows immutable Check position, then ID. Show returns current
Check state and an ascending activity page (`--limit` 1–100, default 50).
`activities` contains stable numeric activity IDs and Assessment references, with
invalidation metadata on invalidation activities; `assessments` contains the
Assessment payloads for assessment activities in that page. Retained Assessment
payloads also expose any appended `invalidation` metadata. Use its `next_cursor`
with `--after` for the next page; cursors are activity IDs, not Assessment IDs.
A null cursor ends history. Empty pages beyond the last ID have a null cursor.
Current state may be newer than the history page. Histories never expand to an
unbounded dump. All commands support text and `--json` output and the same Workspace
selection/confinement as Record commands. Check JSON includes `current_verdict`
(`pass`/`fail`, or null for pending), `version`, `project` and the retained
`latest_assessment` (which may be invalidated). `record show` for Tasks embeds
current `checks` summaries, never history; its text output labels pending Checks.

Typed operator RPC additions are `record_recordCheckList` (`record`, optional `compare_revision`),
`record_recordCheckShow` (`record`, `check`, `after`, `limit`, optional `compare_revision`),
`record_recordCheckInvalidate` (`record`, `check`, `invalidation`). Each uses the flattened
Workspace/cwd selection envelope. Responses are a Check array, a bounded Check page,
and an updated Check. Invalidation input contains `expected_version`, `assessment_id`,
`actor`, `message`, optional `revision` and `dirty`. The former unbound
`record_recordCheckAssess` method remains a rejecting diagnostic boundary, not a
supported way to create Assessments.

### Manual attempts and immutable evidence

For a complete two-review handback walkthrough, see [Complete a Task manually](manual-release.md).

Start the Task explicitly, then inspect `record check work <record>`. Freshness starts
at generation 1. No Managed Worktree, Agent Profile or provider launch is needed.
Explicit Manual Execution Mode and confirmed safe ownership/resource state are required
for Manual attempts and completion. These commands do not retire ownership, reconcile
resources or clear holds.
Dispatched Tasks instead use [Check-bound Assignment outcomes](dispatch.md#check-attempts-and-controlled-acceptance), not Manual attempts.

`attempt.json` (use the actual Check ID and observed generation):

```json
{"id":"report-implementation-1","check_id":1,"generation":1,"actor":"operator",
 "evidence":{"kind":"artifact","uri":"urn:report:input","sha256":"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"}}
```

An attempt permanently binds its ID, Task, Check, generation, actor, input evidence
and Task body. Only one attempt per Task may be open. An Implementation attempt binds
the current input; reviews bind the passing Implementation's output and may proceed
only after every earlier Check passes. Reusing an ID with different bindings returns
`attempt-conflict`. A failed Implementation retains its explanation/history and cannot
advance reviews; a new attempt can retry it. A passing Check requires invalidation
before reassessment.

`outcome.json`:

```json
{"attempt_id":"report-implementation-1","generation":1,"verdict":"pass",
 "actor":"operator","message":"Verified the completed report",
 "evidence":{"kind":"artifact","uri":"urn:report:final","sha256":"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb"}}
```

Implementation may produce different output evidence. Reviews must repeat the output
evidence they bound at attempt start. Repository evidence is also supported:
`{"kind":"repository","repository":"personal/project","commit":"<full 40-hex SHA>"}`.
An artifact requires a nonblank URI plus full 64-hex SHA-256; mutable URLs or paths alone
are insufficient. `--input-file -` reads strict JSON from stdin. Unknown fields are
rejected, including unknown fields inside Finding and verification entries.

Outcomes may additionally contain `findings` (`severity`, optional `blocking`, `message`),
`verifications` (`finding_id`, `expected_version`, `message`) and `disposition`
(`complete` by default, `handback`, or `interrupted`). New Findings inherit the attempt's
Check, new Assessment, actor and evidence; callers cannot substitute origin IDs.
A failed review must explicitly choose `handback` or `interrupted`:

- `handback` atomically retains the failed Assessment and Findings, advances freshness,
  invalidates **every** current Assessment and closes outstanding attempts. Remediation
  starts from the reviewed deliverable. Implementation and all reviews rerun in their
  original order with unchanged Check identities and pinned profiles.
- `interrupted` closes the attempt without an Assessment, Findings, verification or
  invalidation. It requires a failed review verdict and empty Finding/verification lists;
  a new attempt can retry that review without rerunning prior passing Checks.
- Failed Implementation retains its Assessment and explanation, never permits review
  advancement and cannot request handback/interruption.

Example review-specific fields (alongside the bound outcome fields above):

```json
{"verdict":"fail","disposition":"handback",
 "findings":[{"severity":"major","blocking":true,"message":"Correct validation"}]}
```

On rerun, the owning Check supplies, for example,
`"verifications":[{"finding_id":2,"expected_version":2,"message":"Fix verified"}]`.
Implementation may `respond --response fixed` to propose a fix but cannot verify a
reviewer's Finding. A passing review with its own unresolved blocking Finding rejects
atomically with `unresolved-check-findings`; no Assessment or other submitted effect
is accepted. Verification ownership is Check identity, not a claimed actor name.

`record check outcome` returns `{attempt, evidence, check, findings, work, blocking_findings}`.
`findings` contains changed Finding snapshots; `work` is freshness after acceptance.
Residual blockers are reported in `blocking_findings` and retain a durable Dispatch
Hold with a diagnostic. Existing safety holds are neither overwritten nor cleared;
verification also does not clear the operator-owned hold.
Exact replay returns the
**original** result even after closure, invalidation, Done and restart. Conflicting
replay returns `outcome-conflict`. Replay never restores historical freshness.
New stale/unauthorized outcomes cause no Assessment, activity, output or acceptance
writes. Actor is operator attribution, not a replacement for Workspace authorization;
Assignment capabilities cannot submit these operator-owned Manual attempts.

To change inputs/deliverables or explicitly invalidate at the same commit:

```sh
forge record check invalidate-work 44 --input-file invalidation.json --workspace personal --json
```

The JSON fields are `generation`, `evidence` (new immutable input), `actor`, `message`.
Editing the Task body also advances freshness and invalidates all current Assessments.
`work` exposes input/output evidence, generation and the latest invalidation's attribution.
Accepted outcomes remain history; old-generation unaccepted submissions return
`stale-generation`. Rerun Implementation and reviews in fixed order. Passing the final
Check does **not** complete the Task: a human must still request `record done`.

The operator RPC methods are `record_recordWorkState` (`record`),
`record_recordAttemptBegin` (`record`, `attempt`), `record_recordOutcomeSubmit`
(`record`, `outcome`), and `record_recordWorkInvalidate` (`record`, `invalidation`),
using the same strict flattened selection envelope and Task-only ownership rules.

## Record Findings (Task review cycles)

Findings retain review issues independently of Check verdicts. Passing a Check
alone never closes a Finding; an outcome must explicitly include verification. Minor Findings default nonblocking; major and critical
Findings default blocking. An explicit `--blocking true|false` overrides that
creation default. Findings have no separate title.

```sh
forge record finding raise 44 --severity major \
  --actor reviewer --message 'Validation missing' --dirty false --workspace personal --json
forge record finding list 44 --limit 50 --workspace personal --json
forge record finding show 44 2 --after 0 --limit 50 --workspace personal --json
forge record finding respond 44 2 --response fixed --expected-version 1 \
  --actor implementer --message 'Corrected validation' --revision aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa
forge record finding resolve 44 2 --expected-version 2 --actor reviewer \
  --message-file verification.md --workspace personal --json
forge record finding reopen 44 2 --expected-version 3 --actor reviewer --message 'Still reproducible'
forge record finding dismiss 44 2 --expected-version 4 --actor reviewer --message 'Not applicable'
forge record finding amend 44 2 --severity minor --blocking false --expected-version 5 \
  --actor reviewer --message 'Impact clarified'
forge record finding note 44 2 --expected-version 6 --actor reviewer --message-file correction.md
```

All mutations require nonblank `--actor` and exactly one nonblank explanation
via `--message` or `--message-file` (`-` reads stdin). Optional `--revision` is a
full 40-hex SHA; `--dirty true|false` is caller-reported, with omission unknown.
List/show accept `--compare-revision` with the same read-only Project-context
comparison rules as Check evidence. No Git operation is performed.

Optional `--check` and `--assessment` origins must belong to the same Task.
An Assessment implies its Check; a conflicting explicit Check fails with
`invalid-finding-origin`. Invalidated Assessments remain valid historical origins.
Raised text, evidence and origins are immutable. Linked Findings have
`verification_check_id` fixed to their originating Check. They reject standalone
`resolve`, `dismiss` and amendments that remove blocking with `verification-required`;
only their Check's evidence-bound outcome may verify them. Unlinked Findings initially
have no verification owner. Assign a review Check explicitly (once only):

```sh
forge record finding assign-verification 44 2 --check 3 --expected-version 1 \
  --actor operator --message 'Review 2 owns verification' --workspace personal --json
```

This is an operator-only mutation. It does not rewrite origins or disposition and
rejects Implementation, foreign Checks and reassignment. Unresolved unlinked blockers
cannot be silently skipped; their hold diagnostic calls for an explicit owner and
verification. For unlinked Findings without an owner, `resolve` records a verification
explanation and evidence, moving an open or awaiting-review Finding to resolved
without changing severity or blocking. `dismiss` similarly closes an unresolved
Finding with a reason. `respond --response fixed|rejected` enters awaiting-review
from open or awaiting-review, retaining every successive response. A response
never closes a Finding or changes blocking. Closed Findings must `reopen` with a
reason before responding; reopening returns to open. `note` appends a correction
or evidence without changing disposition, including on closed Findings.

`amend` requires severity and/or blocking explicitly, retaining old/new severity
and blocking plus its reason. Severity-only amendments never reapply creation
defaults. Amendments and notes leave disposition unchanged. Activity exposes
`response` (fixed/rejected or null) and `amendment` (old/new severity and blocking,
or null). Raised text and origins remain unchanged throughout review cycles.
Every existing-Finding mutation requires `--expected-version`. Invalid transitions
fail `invalid-transition`; stale versions fail `stale-version`, with no activity
or log changes. Empty amendments fail `invalid-finding`. Each successful mutation returns
the observed `version` and atomically appends an attributed activity plus a minimal
`finding-activity` Record Update (`finding_activity_id`).

List returns `{findings, next_cursor}` in ascending Finding ID order. Show returns
`{finding, activities, next_cursor}` with ascending activity IDs. Both support
`--limit` 1–100 (default 50) and `--after`; pass `next_cursor` to continue, null
means the end. Current summaries include the immutable `raised` activity and
`latest_activity`, so a bounded older history page does not hide current state.
All commands support text/JSON and existing Workspace confinement. Wrong Task
ownership is `finding-not-found`; unavailable Workspace records retain existing
non-disclosure behavior. Blank attribution/explanation is `invalid-finding`,
malformed evidence `invalid-revision`, and invalid pagination `invalid-page`.

Explicit Manual Task completion transactionally enforces all Check
and unresolved blocking Finding gates, reporting all blocker IDs together.
Awaiting-review remains unresolved, including rejected responses. Nonblocking
Findings do not block Done. Completion adds no Finding/Assessment activity.
On Done, raising, severity/blocking amendments and blocking-Finding reopening
fail `record-done`. Valid responses, notes, resolve/dismiss and reopening of
existing nonblocking Findings remain permitted. Notes and valid reviewer
dispositions on existing blocking Findings remain permitted, but closed Findings
still require reopening before responses, and blocking reopening is frozen.
No operation reverses completion or revives Assignment capabilities. Completion
and blocker mutations serialize transactionally; failed operations leave no
partial activities, amendments or Record Updates.

Typed operator RPCs (flattened Workspace/cwd envelope):
- `record_recordFindingList`: `record`, `after`, `limit`, `compare_revision` → Finding list page.
- `record_recordFindingShow`: `record`, `finding`, `after`, `limit`, `compare_revision` → Finding/activity page.
- `record_recordFindingRaise`: `record`, `finding` containing `severity`, optional `blocking`,
  `check_id`, `assessment_id`, plus `actor`, `message`, `revision`, `dirty` → Finding.
- `record_recordFindingResolve`: `record`, `finding` ID, `resolution` containing mandatory
  `expected_version`, `actor`, `message`, optional `revision`, `dirty` → Finding.

- `record_recordFindingMutate`: `record`, `finding` ID, `mutation` containing mandatory
  `expected_version`, `actor`, `message`, optional `revision`, `dirty`, plus a typed
  `change` object → Finding. `change` is one of:
  - `{ "action": "respond", "response": "fixed" }` (or `rejected`)
  - `{ "action": "resolve" }`, `{ "action": "dismiss" }`, `{ "action": "reopen" }`, `{ "action": "note" }`
  - `{ "action": "amend", "severity": "minor", "blocking": false }` (at least one field)
  - `{ "action": "assign-verification", "check_id": 3 }` (operator-only, unlinked Finding)

### Capability-bound Assignment Findings

```sh
forge assignment finding list --after 0 --limit 50 --json
forge assignment finding show 2 --limit 50 --compare-revision aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa --json
forge assignment finding raise --severity major --check 1 --assessment 7 --message 'Validation missing' --dirty false --json
forge assignment finding respond 2 --response fixed --expected-version 1 --message-file - --json
forge assignment finding resolve 2 --expected-version 2 --message-file verification.md --json
forge assignment finding reopen 2 --expected-version 3 --message 'Still reproducible'
forge assignment finding dismiss 2 --expected-version 4 --message 'Not applicable'
forge assignment finding amend 2 --severity minor --blocking false --expected-version 5 --message 'Impact clarified'
forge assignment finding note 2 --expected-version 6 --message-file correction.md
```

All nine commands implicitly target only the authenticated Assignment's Task.
They use protected Assignment delivery (`FORGE_ASSIGNMENT_ID`,
`FORGE_ASSIGNMENT_DAEMON_URL`, `FORGE_ASSIGNMENT_CAPABILITY_SECRET_FILE`), never
operator Workspace selection or endpoint overrides. No Task selector or `--actor`
is accepted. Findings and origin Check/Assessment IDs from other Tasks or
Workspaces are unavailable, even when a related Record is readable through
Assignment context. Unknown and foreign IDs have the same non-disclosing errors.
Grilling Assignments cannot operate on Task Findings.

Every operation revalidates delivery and durable Assignment validity. Closed
Assignments and revoked/replaced secret files fail `assignment-capability-denied`.
Task completion requires retirement/reconciliation first, so historical Assignment
credentials do not permit post-Done review. Operator review never revives capabilities
or reverses Task completion. There is no template mutation,
identity registration, or execution orchestration through these commands.

The same explanation, evidence, observed-version, lifecycle, pagination and atomic
Record Update rules apply as for operators. Mutations require exactly one of
`--message` and `--message-file` (`-` reads stdin). Text and JSON expose current
state and bounded history. Each activity retains authenticated Assignment ID as
`actor` and a separate `assignment_id` linking immutable profile/execution
provenance. Operator activities keep `assignment_id: null`, even if actor text
matches an Assignment ID. Neither route requires distinct reviewer identities.
Assignment completion cannot bypass Manual mode, Check/Finding or ownership gates;
a human completes the Task after confirmed retirement and resource reconciliation.

Typed RPC requests contain `assignmentId` and `secret` (no Debug implementation),
with no Workspace/cwd envelope or caller Task/actor override:
- `assignment_findingList`: optional `after`, required `limit`, optional
  `compareRevision` → Finding list page.
- `assignment_findingShow`: `finding`, optional `after`, required `limit`, optional
  `compareRevision` → Finding/activity page.
- `assignment_findingRaise`: `severity`, optional `blocking`, `checkId`,
  `assessmentId`, required `message`, optional `revision`, `dirty` → Finding.
- `assignment_findingMutate`: `finding`, mandatory `expectedVersion`, `message`,
  optional `revision`, `dirty`, and `change` → Finding. `change` uses the same
  typed action objects listed above; all six existing-Finding CLI actions use
  this method (including resolve).

Unknown request fields, including Task/actor overrides inside `change`, are
rejected as invalid RPC parameters. Valid requests retain stable domain errors
listed above; the CLI reports allowlisted categories without echoing server
messages, secrets, or delivery endpoints.

## Capability-bound Assignment Checks

```sh
forge assignment check list --compare-revision aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa --json
forge assignment check show 3 --after 9 --limit 50 --json
forge assignment check invalidate 3 --assessment 4 --expected-version 2 --message-file - --json
```

These use only protected Assignment delivery (`FORGE_ASSIGNMENT_ID`,
`FORGE_ASSIGNMENT_DAEMON_URL`, `FORGE_ASSIGNMENT_CAPABILITY_SECRET_FILE`), not
operator Workspace selection or endpoint overrides. No Task selector or `--actor`
is accepted: these operations implicitly target the authenticated Assignment's
Task. They grant no template mutation or arbitrary cross-Task access, even to
Checks of Records readable through the existing one-hop context API. Grilling
Assignments cannot operate on Task Checks. Every operation revalidates delivery
and durable Assignment validity; revoked secret files and closed Assignments fail
with the existing redacted authorization failure. Done Tasks freeze mutations
without extending or reviving capability lifetime.

The same input, evidence, pagination, version, transaction and completion rules
apply as for operators. Mutations require exactly one nonblank `--message` or
`--message-file` (including stdin via `-`). Invalidations retain `actor` derived
from authenticated Assignment identity and a separate
`assignment_id` provenance field; operator mutations have `assignment_id: null`,
even if the supplied actor text happens to equal an Assignment ID. The immutable
Assignment retains its profile/execution provenance. Attribution is not an
independent reviewer identity registry. Text and JSON expose current state and
bounded history using the same views as operator Check commands.

Typed RPCs are `assignment_checkList`, `assignment_checkShow`,
and `assignment_checkInvalidate`. Unbound `assignment_checkAssess` rejects with
`attempt-required`; Check-bound live Assignment outcomes are not enabled in this release. All requests contain
`assignmentId` and `secret` (never Debug-logged). List adds optional
`compareRevision`; show adds `check`, `after`, `limit` and optional
`compareRevision`. Assessment adds `check`, `expectedVersion`, `verdict`, `message`,
optional `revision` and optional `dirty`; invalidation replaces `verdict` with
`assessmentId`. Unknown fields, including caller `actor` or Task selectors, are
rejected. Responses are the same Check array, Check page and updated Check shapes
as the operator APIs. Stable server domain errors are retained; the CLI reports
allowlisted error categories without echoing arbitrary credential-bearing server
messages. No Git commands or automatic evidence collection are performed.

This Check schema requires a fresh development store: no pre-feature Task backfill,
legacy database upgrade or no-Check completion fallback is provided.

## Project Check Templates

A Project's operator-managed Check Template contains mandatory Implementation first,
followed by ordered, required reviews. The whole template is copied when a Task opens. Standalone Tasks use their selected Project;
Spec children use the inherited Project; Wayfinder children use their selected
Project, not every Project in the Wayfinder scope. Projectless Tasks and Projects
without a configured template still receive Implementation alone. All Task deliverables
use the same rules. Snapshot creation and Task opening commit atomically; concurrent
replacement/opening observes a whole template, never mixed criteria. Existing Task
Check IDs, criteria, positions and optional pinned Task Agent Profile revisions never
change when a template or Workspace profile selection changes. Checks cannot be
individually added, edited, retired or rebound; Assessment version changes do not
change their configuration.

```sh
forge project check-template show personal/api --json
forge project check-template preflight personal/api --json
forge project check-template set personal/api --file criteria.json \
  --actor operator --message 'Require review and tests' --expected-version 0 --json
forge project check-template show personal/api --history --after 1 --limit 50 --json
```

The file is an ordered JSON array of objects, for example:

```json
[
  {"name":"Implementation","description":"Deliver the described work","profile_revision":2},
  {"name":"Review","description":"Deliverables have been reviewed","profile_revision":3}
]
```

Names and descriptions must be nonblank and are trimmed before storage. Names must be unique ignoring case and surrounding
whitespace. The first entry must be named `Implementation`; empty templates,
missing/reordered baselines, duplicate names and revision zero are rejected.
To remove reviews, submit Implementation alone. Unknown object fields and malformed
JSON are rejected. `profile_revision` is optional (or null) for Manual work and pins
a positive immutable Task Agent Profile revision, not a live Workspace selection.
Projectless Tasks receive a profile-less Implementation baseline.

The application exposes `validate_record_check_profiles` for later Dispatched
eligibility gates: every Check must have a pinned registered revision whose
prerequisites pass profile preflight. Missing/unusable revisions yield Check-specific
`invalid-check-profile` diagnostics; validation never substitutes a revision, skips
a Check, rewrites a binding or launches an agent. Restore prerequisites or use
Manual work; an existing Task cannot repair a binding by rebinding. Template
snapshots may retain unavailable positive revisions, making such configuration
inspectable without preventing profile-less Manual work. Normal Task dispatch
requires usable pins and all [dispatch safety gates](dispatch.md); Workspace
selection is never a replacement for a missing Check pin.

For sequential cumulative planning, run read-only `check-template preflight` before
opening any Task. It requires Implementation first, Publication last, and a pinned
registered Task profile with a launch policy for every future Dispatched Check.
`preflight --json` prints only `{ok, version, checks: [{name, profile_revision}],
blockers}` and exits 1 when `ok` is false; text output is a one-line verdict, any
blockers and the ordered Check chain. `show` also reports
`stack_preflight.blockers`; an empty list means compatible. Older servers omit the
field; the preflight command fails closed on absence. The observation shares the
template read transaction, does not mutate configuration or create Tasks, and does
not certify hosting/provider readiness.

Pass the observed version to every `task under-spec --expected-template-version
<version>`. In the same write transaction that snapshots the Checks, the server
rejects the Task with `stale-version` when the template was replaced, or
`check-template-blocked` when it has Stack preflight blockers; no Task is created
on rejection. Without the option, Task opening is unguarded (Projects without a
configured template still receive Implementation alone). Older servers reject the
option as an unknown field rather than ignoring it.

Read the observed `version` before replacement. An unconfigured template reads as
version **0**, the profile-less Implementation baseline and empty history; its first replacement requires
`--expected-version 0`. Every successful whole-set replacement (including clearing)
increments the version. Stale writes return `stale-version`; invalid criteria or
blank attribution/explanations return `invalid-check-template`. Failed replacements
leave the current template and history unchanged. Supply nonblank `--actor` and
exactly one nonblank `--message` or `--message-file`; `--message-file -` reads stdin.

Show returns current `version`, ordered `criteria` and `stack_preflight`; with
`--history` it adds a bounded ascending `history` page and `next_cursor` (text
output too). `--after` and `--limit` require `--history`. Each immutable history
entry has an opaque numeric `id`, `version`, the replacement `criteria`, `actor`,
`message` and `created_at_millis` (RFC 3339 UTC in text output).
`--limit` accepts 1–100 (default 50); pass `next_cursor` to `--after` to continue.
Current criteria/version may be newer than the history page. Template configuration
has its own attributed history and never invents a Task Record Update.

Both commands support text and `--json`, bare or qualified Project selectors and
normal Workspace selection. Typed operator RPC methods are
`record_projectCheckTemplateShow` (`project`, `after`, `limit`) and
`record_projectCheckTemplateSet` (`project`, `replacement`), using the flattened
Workspace/cwd envelope. Replacement contains `expected_version`, ordered `criteria`,
`actor` and `message`. The RPC show method always returns
`{version, criteria, history, next_cursor, stack_preflight}`; the CLI drops
`history` and `next_cursor` unless `--history` is passed;
set returns `{version, criteria}`. Project ownership is checked in the repository
and selectors are qualified within the selected Workspace before application work.
Assignment capabilities have no template mutation operation. Stores predating the
schema-7 contracts require fresh development stores; no legacy Task backfill is
provided. The separate [Revision State upgrade](state-upgrades.md) workflow can
preserve schema-7 records when upgrading to schema 8.

## Workflow readiness

```sh
forge ready --workspace personal --json
forge ready --workspace personal --planning --include-hitl --blocked --json
```

By default, readiness lists Open Tasks with all direct prerequisites Done.
`--planning` also includes Specs, Wayfinders and Initiatives; `--include-hitl`
includes Grillings. `--blocked` includes blocked candidates and their direct
unfinished prerequisite IDs in `blocked_by`. Ordering is newest first, like
Record listing. Every result remains in the selected Workspace.

The current `ready` command is a dependency-only frontier, not a complete
execution preflight: it can include a Task under an Open Spec or one with invalid
Stack inheritance. Inspect the parent and Stack evidence separately; authoritative
start/attempt/dispatch operations enforce those gates. It also does not evaluate
Dispatch Holds, Assignment ownership or Check progress; normal Task show/list
exposes those facts separately.

Workflow eligibility is distinct from provider dispatchability. Registration, records,
planning and inspection work without dispatch profiles or a provider binding.
[Dispatch readiness](dispatch.md#configure-dispatch) additionally requires both
profiles, a verified provider binding and present availability; workflow readiness
does not promise an Agent can be provisioned. See [Workspaces](workspaces.md) for
the ownership contract and [Managed Worktrees](worktrees.md) for checkout placement.

## RPC and persistence

All Record RPC methods use the same flattened selection envelope. For example,
the `record_show` request payload is `{"workspace":"personal","id":42}`;
alternatively send an absolute client `cwd`. Creation can select through qualified
Project references. Relative cwd, missing selection and contradictory selectors
are rejected before mutation; the daemon never substitutes its own cwd. Record
responses expose immutable `workspace_id` and qualified Project references.

The application/store contracts enforce ownership and relationship confinement,
not just the CLI. Scoped application instances and repository handles are
request-local; they never persist a default. Internal unselected repositories
remain available for daemon-wide scheduling/diagnostic scans, not operator Record
request routing. SQLite constraints protect immutable ownership and prevent
cross-Workspace scope/relationship insertion. Retained Records, including
Projectless Records and Initiatives, prevent Workspace removal.

Only fresh stores and restart of the current marked schema revision are supported.
Unversioned or incompatible stores fail with `fresh-store-required` before schema
initialization, without conversion, deletion, or reset. Ordinary restart preserves
ownership, scopes, logs, Checks, Assessments, and Findings. A reset is a separate
operator action requiring safe ownership retirement and resource reconciliation.

The supported contract uses `RecordCheck`, `record_checks` and `record_findings`,
with `record_id` ownership. Operator methods and requests use Record-prefixed names
and a `record` selector; old method names and owner selectors have no aliases.
Record creation and discovery reject obsolete classification inputs rather than
ignoring them. Generic naming does not expand ownership beyond Tasks or relax
same-owner linkage and selected-Workspace authorization.
