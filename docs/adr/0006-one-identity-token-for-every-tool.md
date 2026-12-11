---
Status: accepted
---

# One Identity Token for every Tool, checked against each Tool's own Issuers

Some Agents run in a Workshop, where the same-uid trust of a Unix socket isolates nothing, so a Tool needs proof of who is calling. Forge gives that proof once for the whole family: an Identity Token is a signed statement naming an opaque Principal (a UUIDv4), and it is valid for every Tool. It carries no Name and no permissions. Each Tool keeps its own list of Issuers it trusts and decides for itself what a Principal may do. forge-crew issues a token for every Agent it starts and is the only Issuer for now. A Tool checks a token offline and never calls the Issuer, so [ADR-0002](0002-forge-is-a-family-of-independent-tools.md) still holds.

The token is PASETO `v4.public` (Ed25519), signed and checked with the fixed implicit assertion `forge-identity-v1`. Its claims are `sub` (the Principal), `iat`, an optional `exp` that is honoured when present (none in v1) and `start` (the Start id, informational). An Issuer is its public key, written as PASERK `k4.public`; the token's footer names it by `kid` (`k4.pid`). One shared library crate signs and checks tokens. Like the contract crate of [ADR-0004](0004-tools-share-one-contract-crate.md), it is neither a Tool nor forgeup.

## Considered Options

- **JWT**: rejected. Its `alg` header invites algorithm-confusion bugs. PASETO `v4.public` leaves no algorithm to choose.
- **A Forge-specific signed format**: rejected. We would own every encoding and versioning edge case.
- **A dedicated identity Tool**: rejected for now. It would be a new Tool with no second user; the issuer list per Tool lets one join later.
- **Principals namespaced by Issuer**: rejected. A Principal must survive a key rotation, so every trusted Issuer may name any Principal. Trusting an Issuer means trusting it fully.
- **forgeup setting up trust**: rejected. It would need code that knows about identity, or a Tool Contract bump. The Operator adds an Issuer to each Tool by hand.

## Consequences

- A token stands for its Principal, not a Session or a process. It survives `/clear` and restarts, and a Stop never ends a Principal; Tools block or retire it on their side.
- Tokens do not expire in v1. Rotating the Issuer's key stops new tokens being signed with the old one, but old tokens are refused only once each Tool removes the old key from its list (add the new key, then remove the old).
- Inside its own Place a token is readable by design. Passed into a Workshop as an inherited environment variable, it also lands in LXD's root-only database and operations API while the Agent runs; this is accepted because same-uid host processes are trusted anyway.
- Profiles are not a trust boundary. A cloned Profile copies the Issuer's key and each Tool's trust list, so each Profile accepts the other's tokens until the Operator rotates the key in the clone.
- A token holds no permissions, so adding a Tool or a permission never reissues tokens.
