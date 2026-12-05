# Forge

Forge tracks project work from planning to completion. A local daemon
keeps Projects, Specs, Tasks, and managed Git worktrees in
SQLite; the `forge` CLI operates on that shared state.

- **Plan work:** register a Forge Workspace and its Git Projects, then create Specs and Tasks.
- **Isolate implementation:** give Tasks their own managed worktrees and branches.
- **Stay in control:** Forge never starts work by itself and cannot launch an Agent.

The daemon serves a read-only [Records dashboard](docs/development.md#browser-and-rpc)
at `/records`, with Workspace selection, type/status filters, date sorting,
pagination, safe Markdown details, and explicit Refresh. Browsing state stays in
the URL; there are no browser mutations or live updates. Daemon status remains
at `/` (with its `/status` fragment).

## Quickstart

You need Linux (macOS and Windows are planned but not yet supported), `forgeup`, and a matching
`forge` / `forge-server` pair registered with Forgeup. To build and register them,
follow [source setup](docs/development.md#build-and-register-a-revision)
(Rust 1.98.0 or newer).

Select your registered Revision, replacing `dev` with its selector or alias:

```sh
forgeup use dev
forgeup daemon start
forge status
```

Ensure [Forgeup's managed bin directory](crates/docs/forgeup.md#locations-and-recovery)
is on `PATH`. Ordinary `forge` commands use the selected Revision and ensure its
managed daemon is running; you do not need to start a separate server.

## Example workflow

A Forge Workspace owns a fixed canonical root containing its Projects. A Project
registers a Git repository's **main checkout**, with an `origin` remote and an
initial commit. Replace `/repos` and `/repos/alpha` with existing absolute paths:

```sh
forge workspace add personal --root /repos
forge add project /repos/alpha alpha --workspace personal
cd /repos/alpha
forge here
forge spec open --body 'Deliver the migration' --project alpha
```

Use the Spec ID printed by that command to open a Task:

```sh
forge task under-spec --body 'Implement the migration' --spec <spec-id>
```

Start the Spec when its plan is ready, then start and complete the Task with
its returned ID:

```sh
forge record start <spec-id>
forge record start <task-id>
forge record done <task-id> --message 'Implemented and verified'
```

Records move from `open` to `in-progress` to `done`, and `forge record reopen`
returns one to `open`. A Task under an Open Spec cannot start, a Record cannot
start until the Records it waits for are done, and a parent cannot be completed
while a child is unfinished. Nothing else refuses a move: Checks and Findings are
optional notes. See [the lifecycle](docs/records.md#lifecycle). Nothing runs
automatically: each step is an explicit command.

## Agent skills

Install the skills with the [Skills CLI](https://skills.sh):

```sh
npx skills add albizures/forge

# Required extra skills
npx skills add mattpocock/skills --skill prototype research grill-with-docs pr

# Optional extra skills
npx skills add mattpocock/skills --skill grill-me writing-for-agents improve-codebase-architecture
```

| Skill | Description |
| --- | --- |
| [forge](skills/forge/SKILL.md) | Track work in Forge: Records, claiming and completing Tasks, ready work, Checks and Findings, and worktrees. |
| [spec](skills/spec/SKILL.md) | Publish a Spec and plan it into a linear chain of Tasks, or add missing Tasks to its plan. Requires the `forge` skill. |
| [grilling](skills/grilling/SKILL.md) | Stress-test a plan or idea through structured questions and explicit decisions. |
| [broker](skills/broker/SKILL.md) | Exchange Messages with other running coding agents and spawn new ones. Requires an installed [broker](docs/broker.md). |
| [domain-modeling](skills/domain-modeling/SKILL.md) | Clarify domain terminology, maintain a glossary, and record architectural decisions. |
| [review-implementation](skills/review-implementation/SKILL.md) | Review a Task's changes against what the Task and its Spec asked for. |
| [review-coding-standards](skills/review-coding-standards/SKILL.md) | Review code changes against the project's coding standards. |

Each skill directory is directly installable and includes its required local
references. To install `spec` individually, also install its named dependency:

```sh
npx skills add albizures/forge --skill spec forge
```

Agents resolve dependencies by skill name, not relative installation paths. A
missing dependency is reported for user-controlled installation. The Forge skill
uses installed CLI help; no Forge source checkout or online manual is required.

## Documentation

| Guide | Contents |
| --- | --- |
| [CLI examples](docs/cli-examples.md) | Illustrative commands for repository readers; installed skills use CLI help |
| [Workspaces](docs/workspaces.md) | Registration, selection, filesystem boundaries, and configuration ownership |
| [Projects](docs/projects.md) | Workspace-local identities, nested main checkouts, and canonical roots |
| [Records](docs/records.md) | Scope, lifecycle, relationships, Checks and Findings, and readiness |
| [Managed worktrees](docs/worktrees.md) | Checkout creation, setup hooks, safety checks, and recovery |
| [Forgeup operations](crates/docs/forgeup.md) | Revision registration, selection, daemon lifecycle, and recovery |
| [Revision State upgrades](docs/state-upgrades.md) | The schema 20 to 21 upgrade, dropped data and the archive, activation, limited rollback, and crash recovery |
| [Broker](docs/broker.md) | Messages between coding agents, independent of Forge: installation, upgrades, backups, rollback, and accepted limits |
| [Development](docs/development.md) | Source setup, manual daemon endpoints, browser/RPC, and verification |
| [Database structure](crates/store/README.md) | SQLite tables, relationships, constraints, indexes, and initialization |
| [Management Protocol](crates/docs/management-protocol.md) | Forgeup's daemon attestation and lifecycle contract |

## Security

The daemon uses **unauthenticated plaintext HTTP** and binds to loopback by
default. Its operator RPC surface can mutate state; keep access restricted to
trusted clients. A non-loopback bind is suitable only for an explicitly trusted
private network, not public exposure.

Workspace selection is routing, not authentication or OS/process isolation.

Authentication, TLS termination, browser mutations, CSRF handling, and CORS access
are not provided by this foundation.

## Development

Run the intended quality gate from the repository root:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
git diff --check
```

These are verification commands, not a claim that the current checkout passes
every gate. See [verification limitations](docs/development.md#verification)
before using results as release sign-off.
