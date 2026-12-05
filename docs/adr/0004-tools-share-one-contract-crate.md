---
Status: accepted
---

# Tools share one small Tool Contract crate

Every Tool and forgeup depend on one small `forge-tool-contract` crate. It holds the Tool Contract's types (the identity and status answers), its fixed names (the socket name rule and the status path), its exit codes, and a conformance test helper that runs a Tool binary through the contract. The crate is neither a Tool crate nor forgeup, so [ADR-0002](0002-forge-is-a-family-of-independent-tools.md)'s rule that Tools never link one another or forgeup still holds. The broker's rule "depends on no Forge crate" loosens to "depends on no other Tool's crate and not on forgeup".

## Considered Options

- **Copy the contract types into each Tool and rely on documentation alone**: rejected. Copies drift silently. A shared conformance helper lets the fixture Tool and every real Tool prove that they conform with the same tests.

## Consequences

- A breaking change in the crate is a Tool Contract version bump, because it is the contract.
- The status query is HTTP/1.1 (`GET /contract/status` on the Tool's socket), so every Tool's socket speaks HTTP/1.1.
