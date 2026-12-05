---
Status: accepted
---

# Readiness is the status query, not sd_notify

forgeup runs each Tool's daemon as a systemd `Type=exec` unit and decides it is ready by polling the Tool Contract's status query, never by systemd's `Type=notify` readiness protocol. The status query already answers only once the store is ready and carries the identity forgeup must match against the pin, so it is the one readiness signal that works under any service manager and for a Tool run in the foreground. That keeps the Tool Contract free of anything platform-specific.

## Considered Options

- **`Type=notify`**: rejected. It would make every Tool send `READY=1` to `$NOTIFY_SOCKET`, a Linux-only obligation hidden in the contract, and long migrations would need `EXTEND_TIMEOUT_USEC` to avoid systemd's start timeout. forgeup would still have to query the status for identity, so it would gain little.

## Consequences

- `systemctl start` returns before the daemon is ready. forgeup polls above the platform seam with a 120 s deadline, leaves a slow daemon running on timeout, and reports exit 8 from the unit as "needs an operator".
- A future macOS or Windows seam needs no readiness support from Tools.
