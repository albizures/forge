# Crew

The Crew context covers starting and stopping coding agents in a Place when a Caller asks, and issuing each one an Identity Token. It knows nothing of the Broker or of the work its Agents do.

## Language

### Agents and Starts

**Agent**:
A coding-agent process that crew started in a **Place** from one **Start**. Starting again with the same **Principal** makes a new Agent that acts as the same Principal.
_Avoid_: worker, child process, session, participant

**Agent Kind**:
The coding-agent program an **Agent** runs, such as Claude Code or Pi.
_Avoid_: vendor, harness, model

**Start**:
A **Caller's** request that crew start one **Agent** in a **Place**, and crew's record of it. A Start makes a new **Principal** unless it asks to reuse one crew issued before.
_Avoid_: Spawn, launch, dispatch, run

**State**:
Where a **Start** stands: reserved, started, uncertain, failed, stopped or **Ended**. Uncertain may become started; failed, stopped and Ended are final.
_Avoid_: outcome, status, result

**Ended**:
The **State** of a **Start** whose **Place** was observed no longer running its **Agent**, without a **Stop**. A Start that cannot be observed is not Ended.
_Avoid_: dead, exited, finished, crashed

**Running**:
Said of an **Agent** whose **Start** is started or uncertain and not **Ended**, including one that cannot be observed.
_Avoid_: alive, active, up

**Stop**:
A **Caller's** request that crew end an **Agent's** process. It never ends the Agent's **Principal**.
_Avoid_: kill, retire, terminate

**Label**:
The name a **Caller** gives an **Agent**, unique among **Running** Agents; it keys a **Roster** entry and is offered to other Tools as a hint.
_Avoid_: name, title, id

**Roster**:
A **Caller's** list of **Agents** to start together, one entry per **Label**. Bringing up a Roster asks for a **Start** for every entry not already **Running**.
_Avoid_: crew file, team, manifest

### Callers

**Caller**:
The **Operator** or **Agent** that asks crew for a **Start** or **Stop**. In the first release only Callers on the host may.
_Avoid_: requester, client, user

**Parent**:
The **Agent** that was the **Caller** of a **Start**. Being the Parent records origin only and grants no authority or supervision; an Agent the **Operator** started has no Parent.
_Avoid_: supervisor, owner

**Child**:
The **Agent** started by a **Start** that has a **Parent**.
_Avoid_: subagent, worker

### Places

**Place**:
Where an **Agent** runs: a **Terminal** together with an **Isolation**.
_Avoid_: host, environment, location

**Terminal**:
How an **Agent** is shown: in a herdr tab, where it can wait for more work, or headless, where it does one piece of work and ends.
_Avoid_: pane, window, mode

**Isolation**:
What separates an **Agent** from the host: none, or a **Workshop**.
_Avoid_: sandbox, container, jail

**Workshop**:
An **Isolation**: a workshop the **Operator** made, which crew starts **Agents** in and never creates, changes or removes.
_Avoid_: container, sandbox, Workspace

**Path Parity**:
Every folder an **Agent** in a **Workshop** works with, and the herdr socket, has the same path inside the Workshop as on the host.
_Avoid_: path mapping, bind mount

### From other contexts

**Principal** and **Identity Token** are Forgeup's terms. Crew issues the Identity Token of every **Agent** it starts.
