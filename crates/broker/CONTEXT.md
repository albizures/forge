# Broker

The Broker context covers how coding agents exchange Messages and start one another. It exists independently of the Records context and has no knowledge of its Records.

## Language

### Participants

**Agent**:
A registered participant that sends and receives **Messages** and may outlive any one of its **Sessions**. In the first release only Claude Code and Pi sessions act as Agents. A subagent is not an Agent; it acts as the Agent whose Session it shares. An Agent registered with an **Identity Token** is bound to its **Principal** for good, and registering again with a token naming that Principal reclaims it.
_Avoid_: assignment, worker, bot

**Session**:
One Claude Code or Pi conversation through which an **Agent** acts. An Agent may have several Sessions over time, from either vendor, but at most one current Session; a Session acts as at most one Agent at a time. An Agent bound to a **Principal** is recognised by its **Identity Token**, whatever Session presents it.
_Avoid_: agent, assignment session

**Name**:
The short, unique label an **Agent** goes by. It stays held when a **Session** ends and passes to another Agent only when its holder is **Retired**.
_Avoid_: address, session ID

**Address**:
The stable reference to which **Messages** for an **Agent** are sent. It is currently written using only the Agent's **Name**, with room for a host later.
_Avoid_: route, pane

**Retire**:
To end an **Agent** for good, by the **Operator** naming it or by a **Session** replacing it, which frees its **Name**.
_Avoid_: delete, kill, stop

**Retired**:
The permanent condition of an **Agent** that was **Retired**. It receives no further **Messages**, its history remains readable, and its **Principal's** **Identity Tokens** are refused.
_Avoid_: ended, deleted, displaced

**Blocked**:
Said of a **Principal** whose **Identity Tokens** the broker refuses. Blocking does not **Retire** the **Agent** bound to it.
_Avoid_: banned, revoked

**Route**:
Replaceable information about where an **Agent's** **Session** currently runs. Changing it does not change the Agent's **Address**, and an Agent may have none.
_Avoid_: address, pane name

**Operator**:
The family's Operator ([Forgeup](../forgeup/CONTEXT.md)) as the broker sees them: an Operator may read, **Spawn**, **Retire**, trust **Issuers** and block **Principals**, but has no **Address** and no **Identity Token** in the first release. A caller is the Operator only by saying so, never by lacking an **Agent's** identity.
_Avoid_: user, agent

**Restricted Socket**:
The broker socket where every request must carry an **Identity Token**, so that **Agents** whose calls the same-user check cannot tell apart are told apart by their tokens.
_Avoid_: restricted listener, sandbox socket, token socket

### Conversations

**Conversation**:
An ordered set of **Messages** among fixed **Participants**, opened by its first Message. It may hold any number of **Calls** and is never closed. The first release has two Participants per Conversation.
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

**Read Position**:
How far into a **Conversation** a **Participant** has been given its **Messages**. It only moves forward, and says nothing about whether a Message was understood or acted on.
_Avoid_: cursor, delivered, acknowledged

**Inbox**:
An **Agent's** view of its unread **Messages**, the **Requests** it has yet to answer, and its own Requests still awaiting a **Reply**.
_Avoid_: mailbox, queue

### Calls

**Request**:
A **Message** that asks for a **Reply**.
_Avoid_: job, task, assignment

**Reply**:
The single **Message** by which a **Recipient** answers a **Request** and settles its **Call**. A clarifying question or progress update is an ordinary Message, not a Reply.
_Avoid_: response, result

**Call**:
A **Request** together with its eventual **Reply**, within one **Conversation**. Each **Recipient** of a Request has its own Call.
_Avoid_: job, dispatch, RPC

**Outcome**:
The replier's own claim, carried by a **Reply**, that a **Request** went ok or failed. Declining a Request is a failed Outcome.
_Avoid_: status, result, verdict

**Ended**:
The condition of an **Agent** whose current **Session** has been observed to stop running. It is withdrawn if that Session is seen again. An idle Agent, or one that cannot be observed, is not Ended.
_Avoid_: dead, lost, idle, failed

**Ended Without Reply**:
What is reported of an unsettled **Call** whose **Recipient** is **Ended**. It does not settle the Call, and a later **Reply** still does.
_Avoid_: failed call, timeout

### Starting agents

**Spawn**:
The starting of a new **Agent** with its **Instructions**, commanded by an Agent or **Operator**. It is started once the Agent's chosen **Session** has been seen, and uncertain when it may have started but was not seen; neither says that the Instructions were read.
_Avoid_: dispatch, assign, launch

**Instructions**:
The text a **Child** is given at its **Spawn**. From an **Agent** they are a **Message**, normally a **Request**; from the **Operator**, who has no **Address**, they are not a Message.
_Avoid_: prompt, task, brief

**Parent**:
The **Agent** or **Operator** that commanded a **Spawn**. Being the Parent records origin only and grants no authority or supervision.
_Avoid_: supervisor, owner

**Child**:
The **Agent** started by a **Spawn**.
_Avoid_: subagent, worker

### From other contexts

**Principal**, **Identity Token** and **Issuer** are [Forgeup](../forgeup/CONTEXT.md)'s terms. The broker trusts its own list of Issuers and decides what each Principal may do.
