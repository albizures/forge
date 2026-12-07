# Setup Hooks run in the caller, not the daemon

The daemon makes a Managed Worktree and leaves it `hook-pending`. The CLI that asked for it then runs the Project's Setup Hook with `/bin/sh -c`, in the new worktree, in the caller's own environment and with no timeout, streams its output to its own standard error, and tells the daemon whether it succeeded. The daemon runs as a service with a minimal environment, where toolchains such as `pnpm` or `cargo` on the caller's `PATH` are missing; the caller is where the work in the worktree will run, so its environment is the one the hook must prepare for. This reverses the old `forge` daemon, which ran the hook itself.

## Considered Options

- **Run it in the daemon's service environment, with its minimal `PATH`**: rejected. Hooks fail for want of the tools they call, or each Operator has to copy their toolchain setup into the service manager's environment.
- **Pass the caller's environment to the daemon and run it there**: rejected. Every create would carry the caller's whole environment, secrets included, over the socket, and the daemon would run untimed child processes on a caller's behalf, which only the caller can watch or stop.

## Consequences

- A hook's result depends on who ran `create`: two callers with different environments can get different results.
- A failed hook, or a caller that dies during it, leaves the worktree `hook-pending`, and running `create` again reruns the hook.
- Concurrent hook runs for one Worktree Id are not guarded. One Worktree Id belongs to one caller.
- The daemon never runs a Project's command, so the hook string is stored and handed out but never executed or logged by it.
