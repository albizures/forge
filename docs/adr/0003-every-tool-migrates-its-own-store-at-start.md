---
Status: accepted
---

# Every Tool migrates its own store at start; the record system starts fresh

Every Tool's daemon migrates its own store when it starts: forward only, after a checked backup, in one transaction with integrity checks, refusing to start on failure. This is the broker's CONTRACT-4, extended to every Tool, and it retires CONTRACT-1 (no automatic conversion of Forge's stores) together with forgeup's copy-first upgrades. The record system makes a hard break when it becomes `forge-records`: it starts from a fresh schema baseline, existing records and old revisions are discarded, and no upgrade path from schema 21 or earlier exists.

## Considered Options

- **Keep the old forgeup as a frozen bridge to schema 21**: rejected. Forge has no users whose data must survive, so a bridge would preserve machinery for nothing.
- **Keep CONTRACT-1 and forgeup-driven upgrades for the record system only**: rejected. It leaves two migration models in one family and keeps forgeup coupled to one Tool's storage.

## Consequences

- Steps that need more than SQL must still fit inside the start-time migration and its checks.
- The schema-20 contract, the 20→21 step and forgeup's upgrade workflow are deleted rather than maintained.
