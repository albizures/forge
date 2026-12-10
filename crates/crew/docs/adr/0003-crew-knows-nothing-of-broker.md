# Crew knows nothing of broker

Crew's code, prompts and messages never name forge-broker. The started Agent registers itself with its Identity Token and introduces itself to its Parent; the text that tells it to is a template in the forge-crew skill, which the Caller fills in and passes as the prompt. Crew hands the Agent only its Identity Token, Label and Start id. This keeps root [ADR-0002](../../../../docs/adr/0002-forge-is-a-family-of-independent-tools.md) in its strong form: crew works with any messaging, or none, and broker never learns about Starts.

## Considered Options

- **Crew registers or reserves the Child in broker**: rejected. It is one Tool calling another, and keeps broker's reservations and hidden Children.
- **Crew writes the handshake prompt itself**: rejected. Crew's text would name broker, and every change to the handshake would need a crew release.

## Consequences

- A Parent learns that a Child is gone only from crew (`forge-crew show`), never from broker.
- An Agent that ignores its prompt never registers, and crew cannot tell.
