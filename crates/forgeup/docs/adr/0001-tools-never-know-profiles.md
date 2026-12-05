---
Status: accepted
---

# Tools never know about Profiles; the Tool Shim chooses the directory

A Tool reads only its own `FORGE_<NAME>_DIR` and falls back to a standalone default (`$HOME/.local/share/forge-<name>`). It never reads `FORGE_HOME` or `FORGE_PROFILE` and never computes a Profile path. forgeup's Tool Shim on PATH reads those variables, works out the selected Profile's directory, always sets `FORGE_<NAME>_DIR`, and runs the binary pinned in that Profile. The Profile layout therefore stays private to forgeup. It can change without a Tool Contract bump, and the contract never mentions Profiles.

## Considered Options

- **Each Tool resolves `$FORGE_HOME/profiles/$FORGE_PROFILE/<tool>/` itself through `forge-tool-contract`**: rejected. Every Tool would learn about Profiles, and the layout would become versioned contract, because a layout change would break older Tool CLIs.
- **A multi-call forgeup binary as the shim (rustup style)**: rejected. Shims would break whenever forgeup is moved or removed. Generated shell scripts with the Forge Home written in are enough on Linux.

## Consequences

- Running a pinned binary by its full path instead of through the shim reaches the standalone default, not a Profile, unless `FORGE_<NAME>_DIR` is set by hand.
- Service units set `FORGE_HOME` and `FORGE_PROFILE` so that a daemon's children (such as agents the broker spawns) reach the same Profile through the shims.
- Tool Names are limited to `[a-z][a-z0-9]*` so that each one maps directly to its variable name.
