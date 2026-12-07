# Forge

Forge is a family of independent Tools plus an optional Tool Manager,
`forgeup` ([ADR 0002](docs/adr/0002-forge-is-a-family-of-independent-tools.md)).
Each Tool is a single-purpose `forge-<name>` program with its own CLI, daemon,
store and migrations, and works on its own. Tools never call one another or
share data. `forgeup` installs local builds of any Tool that follows the
[Tool Contract](docs/tool-contract.md), pins a version per isolated Profile and
runs the daemons under the platform's service manager.

The record system is the first member and will become the `forge-records`
Tool. Until then it is the `forge` CLI and its `forge-server` daemon, outside
`forgeup`. It tracks project work from planning to completion: the daemon keeps
Projects, Specs, Tasks, and managed Git worktrees in SQLite, and `forge`
operates on that shared state.

- **Plan work:** register a Forge Workspace and its Git Projects, then create Specs and Tasks.
- **Isolate implementation:** give Tasks their own managed worktrees and branches.
- **Stay in control:** Forge never starts work by itself and cannot launch an Agent.

The daemon serves a read-only [Records dashboard](docs/development.md#browser-and-rpc)
at `/records`, with Workspace selection, type/status filters, date sorting,
pagination, safe Markdown details, and explicit Refresh. Browsing state stays in
the URL; there are no browser mutations or live updates. Daemon status remains
at `/` (with its `/status` fragment).

## Quickstart

You need Linux (macOS and Windows are planned but not yet supported) and Rust
1.98.0 or newer. Build the `forge` CLI and its daemon, `forge-server`, from the
repository root (see [source setup](docs/development.md#build-and-run-a-daemon)):

```sh
cargo build --release -p forge-cli -p forge-server
```

Run the daemon by hand in one shell:

```sh
target/release/forge-server
```

In another shell, point `forge` at it with `FORGE_SERVER_URL` (or pass
`--server-url` to each command); `forge` needs one of them:

```sh
export FORGE_SERVER_URL=http://127.0.0.1:45003/rpc
target/release/forge status
```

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

## Tool Manager: forgeup

`forgeup` is optional and Linux-only for now; it runs daemons as systemd user
services. Every command's details are in `forgeup <command> --help`.

`forgeup` manages two Tools: the broker ([forge-broker](crates/broker/README.md)), and
forge-workspaces ([forge-workspaces](crates/workspaces/README.md), terms in its
[glossary](crates/workspaces/CONTEXT.md)), which registers this machine's Workspace Roots, Projects
and Managed Worktrees. Records runs by hand as in the Quickstart until it joins the family.

One-time setup, from the repository root. Forge Home is `$FORGE_HOME`, by
default `~/.local/share/forge`:

```sh
cargo install --path crates/forgeup --bin forgeup
export PATH="$HOME/.local/share/forge/bin:$PATH"   # also add this to your shell's profile
mkdir -p ~/.config/environment.d
echo 'PATH=$HOME/.local/share/forge/bin:$PATH' >> ~/.config/environment.d/forge.conf
loginctl enable-linger $USER
forgeup doctor
```

The `environment.d` line puts the Tool Shims on the service manager's PATH too,
so daemons and what they start find them, and linger keeps daemons running after you log out. `forgeup doctor` checks the
whole setup and repairs nothing.

Install a build, pin it in the Default Profile and start it. `install` prints
the build's key; any unique prefix of it works:

```sh
forgeup install target/release/forge-<tool>
forgeup pin <tool> <key>
forgeup start <tool>
forgeup status
forge-<tool> <command>
```

For the broker, build it and use the key that `install` prints:

```sh
cargo build --release --locked -p forge-broker
forgeup install target/release/forge-broker
forgeup pin broker <key>
forgeup start broker
forge-broker daemon status
```

For forge-workspaces, the same:

```sh
cargo build --release --locked -p forge-workspaces
forgeup install target/release/forge-workspaces
forgeup pin workspaces <key>
forgeup start workspaces
forge-workspaces daemon status
```

`forge-<tool>` is the Tool Shim: it runs the build pinned in the selected
Profile, against that Profile's data. Clone a Profile for an experiment or an
agent (cloning needs the source's daemons stopped), then select it with
`FORGE_PROFILE` or `--profile`:

```sh
forgeup stop <tool>
forgeup profile create scratch --from default
forgeup start <tool> --profile scratch
FORGE_PROFILE=scratch forge-<tool> <command>
forgeup stop --profile scratch
forgeup profile delete scratch
```

After a bad upgrade, `forgeup rollback <tool>` puts back the previous pin and
the newest store backup that build can open.

To take a Tool out of a Profile, stop it and unpin it; its data stays, and a
later `pin` picks it up again. Once no Profile pins a build, `remove` deletes
it:

```sh
forgeup stop <tool>
forgeup unpin <tool>
forgeup remove <tool> <key>
```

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
| [forge-broker](skills/forge-broker/SKILL.md) | Exchange Messages with other running coding agents and spawn new ones. Requires an installed [forge-broker](crates/broker/README.md). |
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
| [Tool Contract](docs/tool-contract.md) | What a Tool provides so `forgeup` can install, identify, start, stop, check and roll it back |
| [forge-broker](crates/broker/README.md) | Messages between coding agents, a Tool under `forgeup` or standalone: installation, upgrades, backups, rollback, and accepted limits |
| [forge-workspaces](crates/workspaces/README.md) | Workspace Roots, Projects, Managed Worktrees and Setup Hooks on this machine, a Tool under `forgeup` or standalone; terms in its [glossary](crates/workspaces/CONTEXT.md) |
| [Development](docs/development.md) | Source setup, running the daemon, endpoints, browser/RPC, and verification |
| [Database structure](crates/store/README.md) | SQLite tables, relationships, constraints, indexes, and initialization |

## Security

The daemon uses **unauthenticated plaintext HTTP** and binds to loopback by
default. Its operator RPC surface can mutate state; keep access restricted to
trusted clients. A non-loopback bind is suitable only for an explicitly trusted
private network, not public exposure.

Workspace selection is routing, not authentication or OS/process isolation.

Tool daemons listen on owner-only Unix sockets in their Profile's directory:
file permissions are the only access control. Profiles isolate data but are not
a security boundary.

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
