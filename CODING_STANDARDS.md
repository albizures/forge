# Coding standards

These rules govern new and modified Rust code, tests, CLI/RPC contracts, and
shipped skills. Existing violations are not precedent; unrelated cleanup is not
required. Rule IDs are stable references for review findings.

For each change, apply every relevant rule below. A review finding must identify
the rule, affected code, and concrete consequence. An exception requires an
explicit rationale and verification of the alternative in the change description;
changes to safety policy require separate, explicit approval before implementation.

## Architecture and code structure

- **ARCH-1 — Policy ownership.** The records Tool (`crates/records/`) layers
  itself across five internal crates: keep domain types, policies, and application
  interfaces in `forge-records-app`; SQLite persistence and transactional
  enforcement in `forge-records-store`; wire contracts in `forge-records-rpc`;
  request adaptation and dependency wiring in `forge-records-server`; command
  parsing and presentation in `forge-records-cli`, which never depends on the
  server or store crates. The thin `forge-records` binary crate only links the
  CLI and server libraries. Adapters delegate business
  policy rather than independently redefining it. Defensive validation may repeat
  at distinct trust or consistency boundaries.
  Every other Tool crate that layers itself (today `forge-broker`,
  `forge-workspaces` and `forge-memory`) and `forgeup` are exempt: each depends on none of the
  records crates and layers itself.
- **ARCH-2 — Integration boundaries.** Isolate filesystem, process, and
  provider operations behind explicit interfaces so policy can be tested without
  those external systems. Keep Profiles, pinning and service lifecycle in
  `forgeup`; keep the platform's service manager behind its seam; forgeup knows
  the Tool Contract, never a particular Tool.
- **ARCH-3 — Cohesion.** Place changes in a capability-focused module. Extract a
  meaningful capability when extending `lib.rs` would mix responsibilities;
  file length alone does not require extraction. Introduce abstractions for an
  actual boundary or demonstrated reuse, not hypothetical future consumers.
- **ARCH-4 — Dependencies.** Explain each added dependency's purpose and why
  existing workspace dependencies or standard-library facilities are insufficient.
  Keep unrelated refactors out of behavior changes.
- **ARCH-5 — Vocabulary.** Use the canonical terms in the contexts linked from
  [GLOSSARY-MAP.md](GLOSSARY-MAP.md). Resolve conflicting terminology explicitly;
  keep domain definitions in their context rather than copying them here.

## Rust and errors

- **RUST-1 — Explicit state.** Represent domain alternatives with typed values
  and exhaustive enums. Parse wire and stored strings at their boundaries; keep
  unknown or invalid values distinguishable from valid defaults.
- **RUST-2 — Operational errors.** Return errors for expected input, storage,
  network, process, and filesystem failures. Reserve production panics, including
  `unwrap` and `expect`, for established invariants with a locally evident reason.
  Test assertions may panic. `clone` and dynamic dispatch require no blanket ban.
- **RUST-3 — Error handling.** Propagate failures or explicitly handle their
  consequences. Best-effort operations must retain diagnostics and preserve safety
  state when they fail. Scope lint suppressions narrowly and explain their reason.

## Transactions and concurrency

- **TX-1 — Atomic preconditions.** Validate mutable preconditions and commit
  dependent database effects within one transaction. Enforce exclusive ownership
  with database constraints or atomic claims, rather than separate check/write
  operations.
- **TX-2 — Atomic history.** Commit state mutations, required history, evidence,
  and accepted-result records together. A failed transaction leaves none of its
  effects accepted.
- **TX-3 — Replay.** For retryable outcome-acceptance operations, authorize scope
  before replay, return the originally accepted result for an exact retry, and
  reject conflicting retries. Later live state must not rewrite accepted results.
- **TX-4 — External calls.** Keep Git, filesystem, process, and provider calls
  outside database transactions. Revalidate or atomically claim relevant state
  when committing effects that depend on observations made outside a transaction.

## Recovery and safety

- **SAFE-1 — Partial failure.** For external effects whose interruption could
  duplicate work or make cleanup unsafe, persist sufficient intent and resource
  identity to reconcile after restart. Retry only when duplication is prevented
  or the operation is explicitly safe to repeat.
- **SAFE-2 — Uncertainty.** Preserve unknown outcomes as unknown. Timeouts or
  failed lookups alone do not establish that an operation failed or a resource is
  absent.
- **SAFE-4 — Destructive operations.** Verify ownership and canonical filesystem
  boundaries before cleanup. Missing evidence does not grant permission. Preserve
  resources for explicit repair when ownership or removal safety is uncertain.

## Security

- **SEC-1 — Workspace selection is routing, not authentication.** Selecting a
  Workspace or Project chooses where a request applies; it never grants or proves
  identity. Do not treat selection as an access-control boundary.
- **SEC-2 — Secrets.** Keep secrets out of logs, errors, and ordinary output; test
  redaction on changed exposure paths.
- **SEC-3 — Processes.** Invoke programs with explicit argument arrays. Use shell
  execution only for intentional shell-command features, and preserve their
  documented trust boundary.

## Storage and interface contracts

- **CONTRACT-2 — Wire compatibility.** Assess compatibility explicitly when
  changing a Tool's CLI arguments, socket requests, serialized fields or
  machine-readable output. Make breaking changes intentional and tested; preserve
  structured output separately from diagnostics. Update affected help, examples,
  and contract tests. The Tool Contract's own commands and status answer fall
  under CONTRACT-3.
- **CONTRACT-3 — Tool Contract.** Follow the [Tool Contract](docs/tool-contract.md):
  - Every Tool implements exactly one Tool Contract version and passes the
    conformance helper in its own tests.
  - Any breaking change to any contract part bumps the version; optional added
    fields don't.
  - The identity fields `name` and `contract` never change.
  - A Tool never depends on forgeup or another Tool.
  - A Tool reads exactly two Forge variables of its own: `FORGE_<NAME>_DIR`,
    which selects its directory, and `FORGE_<NAME>_LOG`, which only sets its
    daemon's log level. It may also read the Identity Token in `FORGE_IDENTITY`
    to identify its caller ([ADR-0006](docs/adr/0006-one-identity-token-for-every-tool.md)),
    and never logs it. It may forward `FORGE_HOME` and `FORGE_PROFILE` unchanged
    to a process started at its request.
- **CONTRACT-4 — Tool migrations.** Every Tool's daemon migrates its own store at
  start: automatically, forward only, after a checked backup, and in one
  transaction with integrity and foreign-key checks. Add a step, which raises the
  schema number, for every change to a released schema. Refuse a damaged,
  foreign, unknown or newer store untouched, and never delete a backup. A failed
  migration or a refused store exits 8. Implement `contract restore`.

- **CONTRACT-5 — Failure output and exit codes.** A Tool's commands fail the
  same way, so that a caller can treat every Tool alike:
  - A failure prints `forge-<tool>: <word>: <message>` on stderr, with an
    optional `hint:` line after it naming a command to run.
  - With `--json`, a failure also prints `{"error":{"word":"…","message":"…"}}`
    on stdout. The `hint:` line is for people and is not in it.
  - Exit codes are families: 1 refused, 2 usage, 6 unavailable, 7 unknown,
    8 operator (only `daemon run`, when a restart cannot help). A Tool may add
    codes of its own for failures that fit none of these.

  `forge-records`, `forge-workspaces` and `forge-memory` follow all of it. `forge-broker`
  follows the exit families, adds exit 5 for a caller whose identity is missing
  or gone, and predates the rest: it prints
  `<word>: <message>` with no program prefix, spaces in its words, a `next:`
  line instead of `hint:`, and no `--json` error object. A new Tool follows the
  rule, not the broker.

## Tests and shipped skills

- **TEST-1 — Behavior.** Test observable behavior and invariants at the boundary
  that owns them. Add integration tests when a change crosses contracts. Every
  bug fix includes a regression test that fails without the fix.
- **TEST-2 — Failure cases.** Cover the failure dimensions affected by the change:
  denied actions, stale evidence, conflicting retries, concurrent claims,
  interrupted effects, or restart recovery. A happy-path test alone does not
  verify a changed safety gate.
- **TEST-3 — Isolation.** Isolate databases, listeners, environment changes, and
  temporary directories so tests pass in parallel. Prefer controlled clocks and
  explicit synchronization over sleeps. A serial pass does not waive a failing
  default-parallel suite.
- **SKILL-1 — Portability.** Keep required references inside each shipped skill's
  directory; resolve other skills by name. Update affected examples and run
  documented-command parser tests and skill-portability tests when changing skills.
  See [Maintaining skills](docs/development.md#maintaining-skills) for fixture rules.

## Verification

- **VERIFY-1 — Required gates.** Run from the repository root:

  ```sh
  cargo fmt --check
  cargo clippy --workspace --all-targets -- -D warnings
  cargo test --workspace
  git diff --check
  ```

  `cargo test --workspace` needs `python3`: the Tool Contract's tests in
  `crates/tool-contract/tests/` run stand-in Tools written in Python, and
  forge-memory's run its session-start script.

  For shipped skill changes, also run:

  ```sh
  cargo test -p forge-records-cli -- documented skill
  cargo test -p forge-workspaces documents
  cargo test -p forge-memory documents
  cargo test -p forge-crew documents
  python3 -m unittest discover -s tests -p 'test_skill_*.py'
  ```

- **VERIFY-2 — Truthful results.** Report checks actually run, their outcomes,
  and any unrun gates or unresolved failures. Distinguish recommendations from
  execution. Local checks do not establish release or recovery readiness; apply
  [Development verification](docs/development.md#verification) and the applicable
  release policy separately.
