# Development and source setup

## Source setup

Install Rust 1.98.0 or newer on Linux, the only supported platform for now. The repository selects
its toolchain through `rust-toolchain.toml`.

Each Tool builds as its own package from the repository root, such as
`cargo build --release --locked -p forge-records`, and its README says how to install it with
`forgeup` and how to run its daemon on a directory of its own without `forgeup`: see
[forge-records](../crates/records/README.md#standalone),
[forge-broker](../crates/broker/README.md#standalone) and
[forge-workspaces](../crates/workspaces/README.md#standalone). A daemon run by hand on a scratch
directory, with the Tool's `FORGE_<NAME>_DIR` pointing its CLI there, never touches a Profile.

## Maintaining skills

When explicitly developing Forge, inspect the source CLI with
`cargo run -p forge-records -- --help` from the repository root. Installed
skills use the installed executable instead.

Keep required skill references inside their skill directory and resolve other
skills by name. Use installed CLI help for syntax rather than duplicating the
manual in a skill. The fenced `sh` blocks in the skills that call `forge-records`
contain one complete command per line, with concrete illustrative arguments and
shell quoting; they are parser fixtures, not a batch script.
`cargo test -p forge-records-cli documented_skill` checks their syntax without
invoking handlers; it does not establish operational safety or authorization.
The [forge-records user guide](../crates/records/README.md) is checked against the
built binary by `cargo test -p forge-records docs`.

The `forge-broker` skill and the broker's [README](../crates/broker/README.md) are
checked the same way against the broker's commands by
`cargo test -p forge-broker documented`, along with code in their text that begins
with `forge-broker`; blocks there may also hold other programs and quoted heredocs.
The binary embeds the skill, and `cargo test -p forge-broker guide` compares them.

`python3 -m unittest discover -s tests -p 'test_skill_*.py'` copies each skill into
an isolated directory and checks local documentation links without sibling skills
or repository docs. Fenced examples describe destination-project files rather
than installation dependencies and are excluded from link checks.

## Verification

Run from the repository root:

```sh
cargo fmt --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
git diff --check
```

`cargo test --workspace` needs `python3`: the Tool Contract's tests run stand-in Tools written in
Python.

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
