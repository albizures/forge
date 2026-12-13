# Forge

Forge is a family of independent Tools plus an optional Tool Manager,
`forgeup` ([ADR 0002](docs/adr/0002-forge-is-a-family-of-independent-tools.md)).
Each Tool is a single-purpose `forge-<name>` program with its own CLI, daemon,
store and migrations, and works on its own. Tools never call one another or
read each other's store ([ADR 0007](docs/adr/0007-what-tools-may-share.md)).
`forgeup` installs local builds of any Tool that follows the
[Tool Contract](docs/tool-contract.md), pins a version per isolated Profile and
runs the daemons under the platform's service manager.

Five Tools are in this repository: [forge-records](crates/records/README.md),
which tracks work from planning to completion in Specs, Tasks and other Records
(terms in its [glossary](crates/records/CONTEXT.md)); forge-workspaces, which
registers this machine's Workspace Roots, the Projects linked in them and their
Managed Worktrees; [forge-memory](crates/memory/README.md), which keeps short, provisional facts
that agents learn in one session and need in later ones; the broker, which
carries messages between coding agents; and
[forge-crew](crates/crew/README.md), which starts and stops coding agents in a
herdr tab or headless, on the host or in a Workshop, and issues each one an
Identity Token. Each runs under
`forgeup` or under a supervisor of your own.

You need Linux (macOS and Windows are planned but not yet supported) and the
Rust version in `rust-toolchain.toml`.

## Tool Manager: forgeup

`forgeup` is optional and Linux-only for now; it runs daemons as systemd user
services. Every command's details are in `forgeup <command> --help`.

`forgeup` manages five Tools: forge-records ([forge-records](crates/records/README.md), terms in
its [glossary](crates/records/CONTEXT.md)), which keeps one board of Projects and their Records; the
broker ([forge-broker](crates/broker/README.md)); forge-workspaces
([forge-workspaces](crates/workspaces/README.md), terms in its
[glossary](crates/workspaces/CONTEXT.md)), which registers this machine's Workspace Roots, Projects
and Managed Worktrees; forge-memory ([forge-memory](crates/memory/README.md), terms in its
[glossary](crates/memory/CONTEXT.md)), which keeps Memories, the provisional facts that agents learn;
and forge-crew ([forge-crew](crates/crew/README.md), terms in its
[glossary](crates/crew/CONTEXT.md)), which starts and stops coding agents.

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

For forge-records, build it and use the key that `install` prints:

```sh
cargo build --release --locked -p forge-records
forgeup install target/release/forge-records
forgeup pin records <key>
forgeup start records
forge-records daemon status
```

For the broker, the same:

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

For forge-memory, the same, and then add its
[session-start hook](crates/memory/README.md#the-session-start-hook) to your agents:

```sh
cargo build --release --locked -p forge-memory
forgeup install target/release/forge-memory
forgeup pin memory <key>
forgeup start memory
forge-memory daemon status
```

For forge-crew, the same:

```sh
cargo build --release --locked -p forge-crew
forgeup install target/release/forge-crew
forgeup pin crew <key>
forgeup start crew
forge-crew daemon status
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
| [forge-records](skills/forge-records/SKILL.md) | Track work in forge-records: finding and registering Projects, Records and their lifecycle, claiming and finishing Tasks, ready work, Checks and Findings, and working a Task in a Managed Worktree. Requires an installed [forge-records](crates/records/README.md), and the `forge-workspaces` skill for worktrees. |
| [forge-workspaces](skills/forge-workspaces/SKILL.md) | Register Projects, create, inspect and remove their Managed Worktrees, find which Workspace, Project or worktree a folder is in, and check that forge-workspaces agrees on its Projects with forge-records or forge-memory, whichever you use together with it. Requires an installed [forge-workspaces](crates/workspaces/README.md). |
| [forge-memory](skills/forge-memory/SKILL.md) | Write down facts that later sessions need, confirm those relied on, and review them until each reaches the docs or is dropped. Ships the script that loads them at session start. Requires an installed [forge-memory](crates/memory/README.md). |
| [spec](skills/spec/SKILL.md) | Publish a Spec and plan it into a linear chain of Tasks, or add missing Tasks to its plan. Requires the `forge-records` skill. |
| [grilling](skills/grilling/SKILL.md) | Stress-test a plan or idea through structured questions and explicit decisions. |
| [forge-crew](skills/forge-crew/SKILL.md) | Start, check and stop other coding agents in a herdr tab or headless, on the host or in a Workshop, and hand them work over the broker. Requires an installed [forge-crew](crates/crew/README.md), and the `forge-broker` skill for the hand-off. |
| [spin-off](skills/spin-off/SKILL.md) | Start a new agent on this machine, briefed with the current conversation's context, focused on what you name. Requires an installed [forge-crew](crates/crew/README.md) and [forge-broker](crates/broker/README.md). |
| [forge-broker](skills/forge-broker/SKILL.md) | Exchange Messages with other running coding agents. Requires an installed [forge-broker](crates/broker/README.md). |
| [domain-modeling](skills/domain-modeling/SKILL.md) | Clarify domain terminology, maintain a glossary, and record architectural decisions. |
| [review-implementation](skills/review-implementation/SKILL.md) | Review a Task's changes against what the Task and its Spec asked for. |
| [review-coding-standards](skills/review-coding-standards/SKILL.md) | Review code changes against the project's coding standards. |

Each skill directory is directly installable and includes its required local
references. To install skills individually, name them, together with the
skills they require:

```sh
npx skills add albizures/forge --skill forge-records forge-workspaces
npx skills add albizures/forge --skill forge-memory
npx skills add albizures/forge --skill spec forge-records forge-workspaces
npx skills add albizures/forge --skill grilling forge-broker domain-modeling review-implementation review-coding-standards
npx skills add albizures/forge --skill forge-crew forge-broker
npx skills add albizures/forge --skill spin-off
```

Agents resolve dependencies by skill name, not relative installation paths. A
missing dependency is reported for user-controlled installation. The
`forge-records`, `forge-workspaces` and `forge-memory` skills use the installed CLIs' help; no
Forge source checkout or online manual is required.

### Agent workflow

The Tools never call each other; the skills compose them. A Spec is settled
with `grilling`, published and planned into a chain of Tasks with `spec`, and
each ready Task is worked with `forge-records`, which takes the agent through
three steps in order:

1. **Start the Task.** `forge-records record start` claims it; a refused start
   means the Task is taken or not ready, and nothing is built.
2. **Create its worktree.** `forge-workspaces worktree create` makes a Managed
   Worktree of the Task's Project, with the Task's Record Identifier as the
   Worktree Id and `task/<id>` as its branch unless the Task names another.
3. **Record the Checkout.** `forge-records checkout set` stores the worktree's
   path as the Task's Checkout, so anyone reading the Task can find its work.

Steps 2 and 3 are safe to repeat after a failure; step 1 is never undone. The
agent works in the worktree, records reviews from `review-implementation` and
`review-coding-standards` as Checks and Findings on the Task, and marks it
Done. Once the branch is pushed it removes the worktree with
`forge-workspaces worktree remove`; the Task keeps its Checkout.

A Project is one Project Id, such as `forge`, that you choose and use in every
Tool; no Tool checks it against another
([ADR 0008](docs/adr/0008-project-ids-are-matched-across-tools-by-convention.md)).
Agents ask forge-workspaces which Project a folder belongs to and pass the id to
forge-records and forge-memory. They may register a Project once you confirm its id, in each Tool
you use Projects with. The Operator registers Workspaces, sets Setup Hooks,
changes and removes Projects, and runs the daemons through `forgeup`. If you use
forge-workspaces together with forge-records or forge-memory, the
`forge-workspaces` skill's drift check compares its Projects with each of them, and
reports where they disagree and how to fix it.

## Documentation

| Guide | Contents |
| --- | --- |
| [Tool Contract](docs/tool-contract.md) | What a Tool provides so `forgeup` can install, identify, start, stop, check and roll it back |
| [forge-records](crates/records/README.md) | Projects, Records, their lifecycle, Checks and Findings, readiness and Checkouts, a Tool under `forgeup` or standalone: installation, upgrades, backups, rollback, and accepted limits; terms in its [glossary](crates/records/CONTEXT.md) |
| [forge-broker](crates/broker/README.md) | Messages between coding agents, a Tool under `forgeup` or standalone: installation, upgrades, backups, rollback, and accepted limits |
| [forge-crew](crates/crew/README.md) | Starting, observing and stopping coding agents in a Place, Rosters, Identity Tokens, turning on Isolation with the Workshop template, troubleshooting and accepted limits, a Tool under `forgeup`; terms in its [glossary](crates/crew/CONTEXT.md) |
| [forge-workspaces](crates/workspaces/README.md) | Workspace Roots, Project Links, Managed Worktrees and Setup Hooks on this machine, a Tool under `forgeup` or standalone; terms in its [glossary](crates/workspaces/CONTEXT.md) |
| [forge-memory](crates/memory/README.md) | Memories, their use and age, the Index and the hook that loads it in Claude Code and Codex, where removed text may remain, and accepted limits, a Tool under `forgeup` or standalone; terms in its [glossary](crates/memory/CONTEXT.md) |
| [Development](docs/development.md) | Source setup, skill maintenance, and verification |
| [Records database structure](crates/records/store/README.md) | forge-records' SQLite tables, relationships, constraints and indexes |

## Security

Naming a Workspace or a Project is routing, not authentication or OS/process isolation.

Tool daemons listen on owner-only Unix sockets in their Profile's directory:
file permissions are the only access control. Profiles isolate data but are not
a security boundary.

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
