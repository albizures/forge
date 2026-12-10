# Agents are started by the Caller, not the daemon

For a Start, the daemon reserves the Start, makes or checks the Principal, signs the Identity Token, returns it to the CLI and keeps the record. The CLI then launches the Place in the Caller's own environment, detached from itself, and reports the result; a Stop is carried out the same way. The daemon runs as a service with a minimal environment, and an Agent must run with the Caller's toolchains, account folder and herdr. This mirrors forge-workspaces [ADR-0001](../../../workspaces/docs/adr/0001-setup-hooks-run-in-the-caller.md) and reverses broker's Spawn, whose daemon launched Agents.

## Considered Options

- **The daemon launches, as broker's Spawn did**: rejected. Headless Agents would get the service's environment and die with crew's unit on every restart or upgrade unless crew managed service-manager scopes.
- **Pass the Caller's environment to the daemon**: rejected. Every Start would carry the Caller's secrets over the socket.

## Consequences

- A CLI that dies midway leaves the Start uncertain; asking again with the same Start id returns the stored State.
- Starting an Agent on another machine means running crew's CLI on that machine. Crew daemons starting Agents for one another would need a daemon-side launcher and a new decision.
- The token passes through the CLI to the Agent's environment and is never stored by crew.
