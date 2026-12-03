# Development and source setup

## Build and register a Revision

Install Rust 1.98.0 or newer on macOS, Windows, or Linux. The repository selects
its toolchain through `rust-toolchain.toml`.

From the repository root, build Forgeup and a matching CLI/daemon pair together:

```sh
cargo build --release -p forgeup -p forge-cli -p forge-server
```

The following examples use a POSIX shell. On Windows, use the corresponding
shell syntax and executables with the `.exe` suffix.

```sh
export PATH="$PWD/target/release:$PATH"
forgeup register --source-label local \
  --cli "$PWD/target/release/forge" \
  --daemon "$PWD/target/release/forge-server" \
  --local-build-alias dev
```

Forgeup snapshots both executables. Select that registered Revision:

```sh
forgeup use dev
```

Put Forgeup's **managed bin directory before `target/release` on `PATH`** so
`forge` resolves to the selected snapshot rather than a later local rebuild.
Find the platform-specific location in
[Forgeup locations](../crates/docs/forgeup.md#locations-and-recovery). For example,
on Linux with default XDG locations:

```sh
export PATH="$HOME/.local/share/forgeup/bin:$PATH"
forgeup daemon start
forge status
```

Persist the appropriate PATH entries in your shell configuration. Ordinary
`forge` commands attest their executable to the Active Forge Revision, ensure
its managed daemon, and use its registered endpoint. An absent selection, stale
CLI, invalid registry, or daemon failure produces recovery guidance; there is
no fallback to a default manual endpoint. Use `forgeup doctor` and `forgeup logs`
for diagnosis. `forge --build-info --json` works offline.

Rebuilding does not update an existing immutable registration. See
[Replacement Registration](../crates/docs/forgeup.md#register-a-revision) before
replacing artifacts under the same selector; retained state is not disposable.

## Run a manual daemon

For direct development without managed lifecycle resolution:

```sh
cargo run -p forge-server --bin forge-server
```

In another shell, explicitly target that daemon:

```sh
export FORGE_SERVER_URL=http://127.0.0.1:45003/rpc
cargo run -p forge-cli --bin forge -- status
```

`--server-url` overrides `FORGE_SERVER_URL`. Either bypasses Forgeup lookup,
attestation, and lifecycle work completely. Unset `FORGE_SERVER_URL` before
returning to managed usage.

The default listener is `127.0.0.1:45003`. Set `--bind-addr` or `FORGE_BIND_ADDR`
to change it; the flag wins:

```sh
cargo run -p forge-server --bin forge-server -- --bind-addr 127.0.0.1:45004
cargo run -p forge-cli --bin forge -- status --server-url http://127.0.0.1:45004/rpc
```

Stop the daemon with Ctrl-C; SIGTERM also requests graceful shutdown where
supported. A non-loopback bind is unauthenticated: use only an explicitly
trusted private network. Startup logging warns about this boundary.

A manual daemon defaults to `forge.sqlite3` in its working directory;
`FORGE_STORE_PATH` selects another store. Startup takes a non-blocking exclusive
advisory sidecar lock and rejects a second owner before binding the listener.
This prevents competing daemon ownership, not deliberate direct SQLite access.
Managed daemons instead use Forgeup's isolated per-Revision state.

## Browser and RPC

On the default manual listener, open <http://127.0.0.1:45003/>. Browser routes
and JSON-RPC share one listener. The server-rendered status page uses locally
served HTMX and refreshes when the user selects **Refresh status**. Its fragment
route is `/status`; the JSON-RPC endpoint is `POST /rpc`. Managed daemon ports
are allocated by Forgeup rather than fixed at 45003.

Open `/records` (or use the status page's **Records** link) for the read-only
Records dashboard. Select a Forge Workspace, optional Record Type/Status
checkboxes, and a date order, then submit **Apply selections (page one)**.
Selections within a filter are ORed; filters are ANDed; no selections mean all.
The default order is Recently updated. Least recently updated, Newest created,
and Oldest created are also available. Equal dates use ascending Record Identifier;
unknown historical dates sort last in every order and are never backfilled.
Cards show the relevant UTC date: creation is the opening Record Update;
last update is the latest Record Update, including Comment additions/deletions and
Relationship changes. Unknown historical dates are labeled, not guessed. No Workspace is selected implicitly, and no
cross-Workspace inventory is shown. All Record Types and Projectless work are
included before filtering. Matching results are counted and paginated at 50 cards.
Normal GET URLs preserve Workspace, repeated `type`/`status` parameters, `sort`,
and `page` (omitted values use defaults). Previous/Next and Refresh preserve
selections; applying the form resets page one. Refresh reads current data without
polling. Invalid query/page input returns 400; missing Workspaces return 404 and
read/render failures return 500, never a successful empty inventory. No registered
Workspaces, no selected Workspace, no matching Records, and unavailable data have
distinct messages. Valid-query error pages retain a retry URL and a return URL;
an out-of-range page offers return to page one with selections preserved. Malformed
queries offer a clean dashboard entry rather than guessing the intended selections.

Open a card title to visit `/records/{id}`. Details show the full safely rendered
Markdown Body, identifier, type/status, Project Scope, UTC creation/update dates,
optional Completion Resolution, the open Finding count and the current verdict
per Check name. Embedded HTML is displayed as text and unsafe
link/image schemes are disabled. **Return to Records** restores the originating
Workspace, filters, sort and page. Missing/foreign Records return a non-disclosing
404; failures return 500 with retry/return navigation. Browser Back and reload use
the ordinary GET URLs; no application-specific JavaScript is required. Cards become
one column on narrow screens; controls have visible labels and keyboard focus.
Long code blocks scroll within the detail view. Browser access is read-only, but
the shared unauthenticated listener also exposes mutating operator RPC: restrict
it to trusted clients as described in [Security](../README.md#security).

Dashboard limitations: list and date reads are built in memory from per-Record
reads, so they are not one snapshot across concurrent changes, and pagination
promises no omissions or duplicates only while the data is unchanged. The
dashboard has no browser mutations, search, Project filters, live updates or
authentication. Markdown links and images with safe protocols may point outside
the host, so a detail page is not a privacy sandbox. No screen-reader or physical
phone audit has been run.

CLI status calls `system.status` over JSON-RPC/HTTP and reports failures on
stderr, with a request timeout of at most 10 seconds.

## Maintaining skills

When explicitly developing Forge, inspect the source CLI with
`cargo run -p forge-cli --bin forge -- --help` from the repository root. Installed
skills use the installed executable instead.

Keep required skill references inside their skill directory and resolve other
skills by name. Use installed CLI help for syntax rather than duplicating the
manual in a skill. [CLI examples](cli-examples.md) remain repository documentation.
Their fenced `sh` blocks and those in the skills contain one complete command per
line, with concrete illustrative arguments and shell quoting; they are parser
fixtures, not a batch script. `cargo test -p forge-cli --bin forge documented_skill`
checks their syntax without invoking handlers; it does not establish operational
safety or authorization.

The `broker` skill and [broker.md](broker.md) are checked the same way against the
broker's commands by `cargo test -p broker documented`, along with code in their text
that begins with `broker`; blocks there may also hold other programs and quoted
heredocs. The binary embeds the skill, and `cargo test -p broker guide` compares them.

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

`cargo test --workspace` needs `python3`: the store's upgrade tests run the
independent comparison script `tests/compare_schema_20_to_21.py` on a synthetic
schema 20 store and its schema 21 upgrade.

Historical runs have encountered ownership-lock/listener failures under
parallel tests (`WouldBlock` / `AddrInUse`) and Forgeup executable registration
failures (`Text file busy`). These are not blanket waivers: the Manual release
verification passed both strict Clippy and the default-parallel workspace suite.
A serial run can help diagnose a failure, but does not substitute for a passing
default-parallel gate:

```sh
cargo test --workspace -- --test-threads=1
```

Recheck these limitations against the current checkout; historical test results
are not release sign-off. Passing local checks does not establish package/install
verification, rollback readiness, or production migration/recovery safety. A
deployment owner must apply the release policy rather than silently waive gates.

Before opening an existing database with upgraded binaries, back it up under the
normal operational policy. Incompatible stores fail with `fresh-store-required`
before initialization; there is no automatic conversion or reset. Explicit managed
copy-and-upgrade is documented in [Revision State upgrades](state-upgrades.md),
including its separate activation, compatibility fence, and recovery tests. Never
rewrite SQLite markers to bypass compatibility checks.
