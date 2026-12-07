# One local daemon over an owner-only Unix socket

- **Status:** Accepted
- **Date:** 2026-12-07
- **Supersedes:** [ADR-001](0001-daemon-first-interfaces.md)

[ADR-001](0001-daemon-first-interfaces.md) put Records behind one central daemon: a `forge` CLI and a separate `forge-server` reached over HTTP on a TCP port, from this machine or from others through Tailscale, with a server-rendered browser dashboard beside the RPC endpoint, and authentication left for later. Records now joins the family as the Tool `records` ([root ADR-0002](../../../../docs/adr/0002-forge-is-a-family-of-independent-tools.md)), so it follows the Tool Contract like the broker and forgeup installs, starts and rolls it back. The remote and browser access were never secured and nothing depends on them.

- **One local daemon per machine.** `forge-records daemon run` serves one directory. It listens only on the owner-only `records.sock` in that directory and refuses peers with another uid, under the broker's local-trust model ([broker ADR-0001](../../../broker/docs/adr/0001-local-trust-over-a-unix-socket.md)): a caller's stated author is a claim between cooperating processes of one user. There is no TCP listener and no endpoint setting; the CLI finds the socket from the same directory.
- **No browser interface.** The dashboard, its routes, templates and assets are removed.
- **One binary through a thin binary crate.** The `forge-records` package links the CLI library and the server library and sends `daemon run`, the daemon half of `daemon status` and `contract …` to the server, everything else to the CLI. The CLI library still has no dependency on daemon code: it depends on the RPC crate, never on the server or store crates.
- **The typed JSON-RPC contract is kept.** The `#[rpc]` traits in `forge-records-rpc` stay the one contract the CLI and the daemon share. The daemon serves them on the Unix socket next to the contract's `GET /contract/status`, behind records' own protocol revision; a mismatch is `version-mismatch`.

## Considered Options

- **Keep HTTP on a TCP port, loopback or over Tailscale**: rejected. Other local accounts and web pages can connect, so it needs authentication and Host and Origin checks first, and no client needs another machine's board yet.
- **Keep the browser dashboard**: rejected. A browser can't reach an owner-only Unix socket, so it would need its own listener and its own authentication, browser origin and CSRF decisions, for a view nobody uses.
- **Keep separate `forge` and `forge-server` binaries**: rejected. forgeup installs and verifies one program per Tool, and the Tool Contract's commands (`daemon run`, `contract identity`, `contract restore`) live in that program.
- **Replace JSON-RPC with hand-written routes, as the broker has**: rejected. It would rewrite the wire of every record command for no gain; the typed traits keep the CLI and the daemon from drifting apart.

## Consequences

- Records is reachable only from the machine and the user running its daemon. Access from another machine, or a browser view, needs a new listener with its own authentication and its own decision.
- A misbehaving process of the same user can act on any Record. Rules about who may act catch mistakes; they do not provide confidentiality.
- The CLI never starts the daemon. When the socket is missing or stale it retries for a bounded time and then fails with `daemon-unavailable`, naming `forgeup start records`.
- Each forgeup Profile, and each standalone `--dir`, is its own board.
