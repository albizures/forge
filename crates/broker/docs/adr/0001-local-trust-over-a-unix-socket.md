# Local trust over a Unix socket

Extended by [ADR-0002](0002-identity-tokens-on-a-restricted-socket.md), which adds Identity Tokens and the Restricted Socket.

The broker listens only on an owner-only Unix socket and refuses peers with another uid. Within that boundary it accepts the Session, or the Operator role, that a caller states, without proof. A sender's identity is therefore a claim between cooperating processes of one user. Anything that could hold a secret for an Agent runs as that user, where its other processes could read the secret.

## Considered Options

- **Fixed loopback TCP port**: rejected. Other local accounts and web pages can try to connect, so it needs authentication and Host and Origin checks from the start, and no first-release client needs it.
- **A token per registration**: rejected. It would stop accidents and casual impersonation but not a determined process of the same user, and it would have to be handed over at every `/clear` and takeover.

## Consequences

- A misbehaving process of the same user can read an Agent's Messages, advance its Read Position or Reply in its name. Rules about who may act or read catch mistakes; they do not provide confidentiality.
- This trust never extends to another listener. A loopback listener, or access from another machine, needs its own authentication and its own decision.
- A browser cannot reach the broker until such a listener exists.
