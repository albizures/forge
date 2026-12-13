---
Status: accepted
---

# What Tools may share

This refines [ADR-0002](0002-forge-is-a-family-of-independent-tools.md), whose main decision stands: Tools are independent, and forgeup is optional. Its rule that Tools never call one another, share data, or link forgeup says less than the family does. Tools already share a contract crate ([ADR-0004](0004-tools-share-one-contract-crate.md)), ids matched by convention ([ADR-0008](0008-project-ids-are-matched-across-tools-by-convention.md)) and one token format ([ADR-0006](0006-one-identity-token-for-every-tool.md)). This ADR says which kinds of sharing are allowed, so that a new one is judged by one rule. The test behind every rule is that each Tool still upgrades and rolls back alone, and that a Profile may hold any subset of Tools.

- **No calls between Tools.** No Tool's CLI or daemon calls another Tool, not even as an optional call. Tools are composed only from outside: by the Operator, agents, skills and out-of-band checks.
- **Shared library crates are allowed** when the crate is neither a Tool nor forgeup, has no daemon or store, and holds only a format, a contract or pure logic. A Tool never links another Tool's crates.
- **Shared files are allowed when no Tool owns them.** Several Tools may read a file that none of them writes or migrates; the Operator or an agent writes it. Its format and parser live in a shared crate. A Tool's own store is never shared.
- **Shared formats only grow.** Every Tool reads every released version. New fields are additive and ignored by older readers. An unknown version is refused with a clear error, and a breaking change is a new format version.
- **forgeup stays unaware** of Projects, Workspaces and memory, and never makes or copies shared files.

## Considered Options

- **Keep ADR-0002 as it is**: rejected. The family already shares more than it says, so it can't tell an allowed kind of sharing from a forbidden one.
- **Replace ADR-0002**: rejected. Its main decision stands; only its rule about sharing needed detail.
- **Optional calls between Tools that degrade when one is absent**: rejected. The caller would still depend on the other Tool's protocol and version, and would behave differently depending on which Tools a Profile holds.

## Consequences

- Whoever uses two Tools together carries facts from one to the other, usually an agent following a skill. Neither Tool notices when the two disagree.
- A Tool keeps the code that reads every released version of a shared format, however old.
- A file that a Tool would have to write or migrate can't be shared. The shared projects file rejected in [ADR-0005](0005-workspace-ids-and-project-references-match-by-convention.md) stays rejected for that reason.
