# Broker

The Broker context covers how coding agents exchange Messages and start one another. It exists independently of Forge Runtime and has no knowledge of Forge's Records.

## Language

### Participants

**Agent**:
A registered participant that sends and receives **Messages** and may outlive any one of its **Sessions**. In the first release only Claude Code and Pi sessions act as Agents.
_Avoid_: assignment, worker, bot

**Session**:
One Claude Code or Pi conversation through which an **Agent** acts. An Agent may have several Sessions over time.
_Avoid_: agent, assignment session

**Name**:
The short label an **Agent** goes by.
_Avoid_: address, session ID

**Address**:
The stable reference to which **Messages** for an **Agent** are sent. It is currently written using only the Agent's **Name**, with room for a host later.
_Avoid_: route, pane

**Route**:
Replaceable information about where an **Agent's** **Session** currently runs. Changing it does not change the Agent's **Address**.
_Avoid_: address, pane name

**Operator**:
The person who commands the broker. An Operator may read and **Spawn** but has no **Address** in the first release.
_Avoid_: user, agent

### Conversations

**Conversation**:
An ordered set of **Messages** among fixed **Participants**, opened by its first Message. The first release has two Participants per Conversation.
_Avoid_: thread, channel, session

**Participant**:
A party to a **Conversation**. Every Participant is an **Agent** in the first release.
_Avoid_: member, subscriber

**Message**:
An immutable entry sent by one **Agent** to one or more **Recipients** in exactly one **Conversation**.
_Avoid_: comment, mail, nudge

**Recipient**:
A **Participant** to whom a **Message** is addressed.
_Avoid_: target, assignee

**Body**:
The text carried by a **Message**.
_Avoid_: message text, prompt

**Inbox**:
An **Agent's** view of the **Messages** addressed to it.
_Avoid_: mailbox, queue

### Calls

**Request**:
A **Message** that asks for a **Reply**.
_Avoid_: job, task, assignment

**Reply**:
The single **Message** that answers a **Request** and settles its **Call**. A clarifying question or progress update is an ordinary Message, not a Reply.
_Avoid_: response, result

**Call**:
A **Request** together with its eventual **Reply**, within one **Conversation**.
_Avoid_: job, dispatch, RPC

**Ended**:
The condition of an **Agent** for which there is evidence that its **Session** no longer runs. An idle Agent is not Ended.
_Avoid_: dead, lost, idle, failed

**Ended Without Reply**:
The reported outcome of a **Call** whose **Recipient** **Ended** before its **Reply**. It does not by itself settle the Call.
_Avoid_: failed call, timeout

### Starting agents

**Spawn**:
The starting of a new **Agent**, including its first instructions, commanded by an Agent or **Operator**.
_Avoid_: dispatch, assign, launch

**Parent**:
The **Agent** or **Operator** that commanded a **Spawn**. Being the Parent records origin only and grants no authority or supervision.
_Avoid_: supervisor, owner

**Child**:
The **Agent** started by a **Spawn**.
_Avoid_: subagent, worker
