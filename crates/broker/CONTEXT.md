# Broker

The Broker context covers how Participants exchange Messages. It exists independently of every other context and knows nothing of who starts its Participants or of the work they do.

## Language

### Participants

**Participant**:
Anything registered with the broker under a **Name**, with an **Inbox**: a coding agent today, perhaps a bridge or a scheduled job later. The broker does not know which kind it is. A Participant may outlive any one of its **Sessions**, and a subagent is not a Participant: it acts as the Participant whose Session it shares. A Participant registered with an **Identity Token** is bound to its **Principal** for good, and registering again with a token naming that Principal reclaims it.
_Avoid_: agent, member, user, bot

**Session**:
One Claude Code or Pi conversation through which a **Participant** acts. A Participant may have several Sessions over time, from either vendor; a Session acts as at most one Participant at a time. A Participant bound to a **Principal** is recognised by its **Identity Token**, whatever Session presents it, and may have several Sessions at once; any other has at most one current Session.
_Avoid_: participant, assignment session

**Name**:
The short, unique label a **Participant** goes by. It stays held when a **Session** ends and passes to another Participant only when its holder is **Retired**.
_Avoid_: address, session ID

**Address**:
The stable reference to which **Messages** for a **Participant** are sent. It is currently written using only the Participant's **Name**, with room for a host later.
_Avoid_: route, pane

**Retire**:
To end a **Participant** for good, by the **Operator** naming it or by a **Session** replacing it, which frees its **Name**.
_Avoid_: delete, kill, stop

**Retired**:
The permanent condition of a **Participant** that was **Retired**. It receives no further **Messages**, its history remains readable, and its **Principal's** **Identity Tokens** are refused.
_Avoid_: ended, deleted, displaced

**Blocked**:
Said of a **Principal** whose **Identity Tokens** the broker refuses. Blocking does not **Retire** the **Participant** bound to it.
_Avoid_: banned, revoked

**Operator**:
The family's Operator ([Forgeup](../forgeup/CONTEXT.md)) as the broker sees them: an Operator may read, **Retire**, trust **Issuers** and block **Principals**, but is not a **Participant** and has no **Identity Token**. A caller is the Operator only by saying so, never by lacking a Participant's identity.
_Avoid_: user, participant

**Restricted Socket**:
The broker socket where every request must carry an **Identity Token**, so that **Participants** whose calls the same-user check cannot tell apart are told apart by their tokens.
_Avoid_: restricted listener, sandbox socket, token socket

### Conversations

**Conversation**:
An ordered set of **Messages** among fixed **Participants**, opened by its first Message. It may hold any number of **Calls** and is never closed. The first release has two Participants per Conversation.
_Avoid_: thread, channel, session

**Message**:
An immutable entry sent by one **Participant** to one or more **Recipients** in exactly one **Conversation**.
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
A **Participant's** view of its unread **Messages**, the **Requests** it has yet to answer, and its own Requests still awaiting a **Reply**.
_Avoid_: mailbox, queue

**Notice**:
What a **Session** is told, unasked, when **Messages** for its **Participant** are waiting: who sent each, in which **Conversation**, and whether it is a **Request** or a **Reply**, never its **Body**. A Session is given Notice of a Message once, and that neither reads the Message nor changes the **Inbox**.
_Avoid_: nudge, notification, alert, announcement, wake

**Notice Position**:
How far into a **Conversation** a **Session** has been given Notice of its **Participant's** **Messages**. It only moves forward, is separate from the **Read Position**, and starts afresh with each new Session.
_Avoid_: cursor, announced, seen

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

### From other contexts

**Principal**, **Identity Token** and **Issuer** are [Forgeup](../forgeup/CONTEXT.md)'s terms. The broker trusts its own list of Issuers and decides what each Principal may do.
