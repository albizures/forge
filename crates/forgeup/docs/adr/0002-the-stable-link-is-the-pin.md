---
Status: accepted
---

# The stable link is the pin; Profiles have no manifest

A Profile records which version of a Tool it pins only as a symlink, `profiles/<profile>/forge-<tool>`, pointing at the installed binary under `tools/<tool>/<key>/`. The same link is what Tool Shims and service units run. A Profile exists when its directory exists and contains a Tool when that link exists. Pinning is an atomic rename of the link. There is no `profile.toml` or other manifest that could disagree with what actually runs.

## Considered Options

- **A per-Profile manifest with links derived from it**: rejected. It would hold the same fact twice, and a crash between writing the manifest and swapping the link would leave them disagreeing.

## Consequences

- The link names `forge-<tool>` sit beside the Tool-owned directories `<tool>/` and can never collide with them, because Tool Names contain no `-`.
- Anything else a Profile must remember, such as a previous pin for rollback, needs its own file or link, not a manifest field.
