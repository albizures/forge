# Every Start and Stop is asked for by a Caller

Crew starts or stops an Agent only when a Caller asks at that moment. It never restarts, retries, schedules or stops anything on its own, and it has no loop or timer: bringing up a Roster is a Caller asking for several Starts, and an entry is started again only after its last Start failed, was stopped or Ended. Crew observes a Place only when a command needs to know, and what it sees never makes it act. This carries forge-records [ADR-0013](../../../records/docs/adr/0013-forge-never-starts-work-by-itself.md) into the Tool that now starts Agents: the problem was autonomous starting, not starting on request.

## Considered Options

- **Restart Agents that Ended, as a Roster option**: rejected. It is the loop ADR-0013 removed, and a setting that turns it on can be turned on by accident.
- **Watch Places on a timer and record Ended as it happens**: rejected. The step from watching to acting is small, and on-demand observation gives the same answer when asked.

## Consequences

- An Agent that dies is noticed only when someone asks (`agents`, `show`, `up`, `stop`); crew never tells anyone.
- An Agent whose Place cannot be observed stays Running and blocks a Roster entry and its Label until a Caller stops it.
