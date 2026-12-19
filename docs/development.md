# Development and source setup

## Source setup

Install Rust 1.98.0 or newer on Linux, the only supported platform for now. The repository selects
its toolchain through `rust-toolchain.toml`.

Each Tool builds as its own package from the repository root, such as
`cargo build --release --locked -p forge-records`, and its README says how to install it with
`forgeup` and how to run its daemon on a directory of its own without `forgeup`: see
[forge-records](../crates/records/README.md#standalone),
[forge-broker](../crates/broker/README.md#standalone),
[forge-workspaces](../crates/workspaces/README.md#standalone),
[forge-memory](../crates/memory/README.md#standalone) and
[forge-crew](../crates/crew/README.md#standalone). A daemon run by hand on a scratch
directory, with the Tool's `FORGE_<NAME>_DIR` pointing its CLI there, never touches a Profile.

## Maintaining skills

When explicitly developing Forge, inspect the source CLIs with
`cargo run -p <package> -- --help`, such as `-p forge-records`, `-p forge-workspaces` or
`-p forge-memory`, from the repository root. Installed skills use the installed executables instead.

Keep required skill references inside their skill directory and resolve other
skills by name. Use installed CLI help for syntax rather than duplicating the
manual in a skill. The fenced `sh` blocks in the skills that call `forge-records`,
`forge-workspaces` or `forge-memory` contain one complete command per line, with concrete
illustrative arguments and shell quoting; they are parser fixtures, not a batch
script. A `forge-memory` command may also take a Body from a quoted heredoc, which
its test skips. Each Tool's test reads every skill's Markdown files, skips other
programs' lines, and parses its own commands, in blocks and in code in running
text, where placeholders such as `<id>` are allowed, without invoking handlers;
it does not establish operational safety or authorization:

```sh
cargo test -p forge-records-cli -- documented skill
cargo test -p forge-workspaces documents
cargo test -p forge-memory documents
```

Each also parses its Tool's own README, and checks that its skill shows
the commands an agent runs; the forge-workspaces test also requires every
top-level command to appear somewhere, and the forge-memory test requires every
command to appear in its README. Each README is also run against its built
binary, every command with `--help`:

```sh
cargo test -p forge-records docs
cargo test -p forge-workspaces docs
cargo test -p forge-memory docs
```

The forge-memory one also checks that the README's hook examples for Claude Code and Codex are JSON
and run the script that the skill ships.

That script, `skills/forge-memory/session-start.py`, has its own tests in
`crates/memory/tests/cli/session_start.rs`:

```sh
cargo test -p forge-memory --test cli session_start
```

They run a copy of the script, away from the repository, with the built `forge-memory` and a
stand-in `forge-workspaces` that answers with the JSON the real one prints. They cover which
Projects are loaded from where, Project Ids given as arguments, either program missing, failing or
hanging, and that each run exits 0. They need `python3`, and take 10 s because the hanging programs
run into the script's time limit. Nothing runs the script against the real `forge-workspaces`: when
its `here` or `project list` JSON changes, change the stand-in's answers too.

The `forge-broker` skill and the broker's [README](../crates/broker/README.md) are
checked the same way against the broker's commands by
`cargo test -p forge-broker documented`, along with code in their text that begins
with `forge-broker`; blocks there may also hold other programs and quoted heredocs.
The binary embeds the skill, and `cargo test -p forge-broker guide` compares them.

The `forge-crew` skill and crew's [README](../crates/crew/README.md) are checked the
same way against crew's commands by `cargo test -p forge-crew documents`, which also
requires every top-level command to appear somewhere and checks that the skill keeps
the commands and warnings an agent needs.

`python3 -m unittest discover -s tests -p 'test_skill_*.py'` copies each skill into
an isolated directory and checks local documentation links without sibling skills
or repository docs. Fenced examples describe destination-project files rather
than installation dependencies and are excluded from link checks. It also checks
what the `spec`, `forge-records`, `forge-workspaces` and `forge-memory` skills must
and must not say: among others, how an agent finds and registers a Project, what
stays the Operator's, when the drift check runs, and when an agent writes,
confirms and reviews Memories without being asked.

## Testing the broker's adapters

The adapters in `crates/broker/adapters/` hand the broker's Notices to the agents' harnesses. They
hold as little logic as they can: what a Notice is and when it is due is tested with the broker.

### Claude Code plugin

```sh
cargo test -p forge-broker --test cli claude_plugin
claude plugin validate .
claude plugin validate crates/broker/adapters/claude
```

The tests copy the plugin's folder away from the repository, take the commands from its own
`hooks/hooks.json`, and run them as Claude Code does, with the hook input on stdin and the built
`forge-broker`. They do so in `sh`, `dash` and `bash`, as far as they are in `/bin`, with nothing
else on the `PATH`, so a hook that needs another program fails. A stand-in takes the place of
`forge-broker` where one fails or hangs, or where only the call matters. They cover each event's
call, exit code and output, subagents and headless runs.

They don't cover Claude Code itself: that exit 2 wakes a session, that the context reaches the
model, and that `timeout` is kept. Try those by hand in an interactive session, with
`claude --plugin-dir crates/broker/adapters/claude`, when Claude Code or the hooks change. A
version is missing from the plugin on purpose, whatever `validate` says: Claude Code then uses the
commit.

### pi extension

```sh
cargo build -p forge-broker
node --test crates/broker/adapters/pi/*.test.ts
```

These need Node 22.18 or newer, which runs TypeScript as it is, and no packages. `cargo test` does
not run them. They load the extension with a stand-in for pi's API, in `support.ts`, which behaves as
pi 1.6.0's documentation, types and source say. `extension.test.ts` puts a stand-in `forge-broker`
on the `PATH` and covers each event's call, how a Notice is handed over while idle and during a run,
aborted and headless runs, a session replaced while a listener runs, and a `forge-broker` that is
missing, too old or hanging. `real-broker.test.ts` runs the built `forge-broker` against a daemon on
a directory of its own, and fails if it is not built.

They don't cover pi itself: that what `turn_end` returns reaches the model, and that Esc does not
lose it. Try those by hand in an interactive session, with `pi -e .` from the repository root, when
pi or the extension changes.

## Verification

Run from the repository root:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build -p forge-broker
node --test crates/broker/adapters/pi/*.test.ts
git diff --check
```

`cargo test --workspace` needs `python3`: the Tool Contract's tests run stand-in Tools written in
Python, and forge-memory's run its session-start script. `node` must be 22.18 or newer, for the
tests of the broker's [pi extension](#pi-extension).

A serial run can help diagnose a failure under parallel tests, but does not substitute for a
passing default-parallel gate:

```sh
cargo test --workspace -- --test-threads=1
```

Recheck these limitations against the current checkout; historical test results
are not release sign-off. Passing local checks does not establish package/install
verification, rollback readiness, or production migration/recovery safety. A
deployment owner must apply the release policy rather than silently waive gates.

Before opening an existing database with an upgraded build, back it up under the
normal operational policy, as each Tool's README describes. Never rewrite SQLite
markers to bypass a Tool's checks of its store.
