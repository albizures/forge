---
Status: accepted
---

# Identity Tokens on a Restricted Socket, with Issuers trusted in broker's store

[ADR-0001](0001-local-trust-over-a-unix-socket.md) left any other listener needing its own authentication. Agents in a Workshop reach the host through a tunnel whose peer is the host user, so the uid check cannot tell them apart. Broker therefore opens a second owner-only Unix socket, the Restricted Socket (`restricted.sock`), where every HTTP request must carry `Authorization: Bearer <Identity Token>` (root [ADR-0006](../../../../docs/adr/0006-one-identity-token-for-every-tool.md)). Identity comes only from the token; identity fields in the body are refused. The one exception is `GET /contract/status`, served without a token as the Tool Contract requires. It is off unless broker's config turns it on, and the daemon refuses to start with it on and no Issuer trusted.

A token holder may register once, binding its Principal to a Name for good, and then send, read, reply, wait and list Agents as itself. It may never act as the Operator, continue or replace another Agent, block Principals or manage trust. A plain register with a token whose Principal is already bound reclaims that Agent and its Name.

Broker refuses a token that is not `v4.public`, has a missing or unknown `kid`, fails the signature check, was made with another implicit assertion, has a missing or malformed `sub`, has an `exp` that has passed, or names a Blocked or Retired Principal. The Issuers and Blocked Principals are kept in broker's store and changed through Operator-only commands on `broker.sock`, with no restart.

## Considered Options

- **A socket per Agent**: rejected. Broker would have to manage the sockets' lifecycle for a launcher it never hears from, and the token already tells callers apart.
- **A token bound to the connection**: rejected. One tunnel carries every Agent of a Workshop over one peer connection.
- **Loopback TCP in v1**: rejected. Workshop needs only a Unix-to-Unix tunnel; TCP waits for an Isolation that needs it.
- **The trust list in `config.toml`**: rejected. In the store it changes without a restart and moves with Rollback and Profile clones like other data.

## Consequences

- On `broker.sock` a token is optional. A host Session without one keeps ADR-0001's trust unchanged, but a host `--continue` against a bound Agent is refused, since that would be impersonation by Session id. A host `--replace` is still allowed and retires it.
- The same-uid accept stays on the Restricted Socket. It keeps other host users out, though it isolates nothing through a tunnel.
- Broker cannot detect a tunnelled `broker.sock`, so keeping `broker.sock` out of an Isolation is the launcher's job.
- The token check is one layer that each listener declares as required or optional. A later federation listener reuses it with its own switch, transport security and Issuer.
- `forge-broker notices` names a Session beside the token. That is not an identity field: it only picks which of the token holder's own Notice Positions and listeners to use, because several Sessions may share one token. `inbox`, `send` and `read` name it too, only to tell the caller whether that Session takes Notices. It travels in a field of its own, and a wrong one cannot reach another Principal's Notices.
