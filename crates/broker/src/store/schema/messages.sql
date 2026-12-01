-- Numbers are never reused, not even if the newest Conversation were deleted.
CREATE TABLE conversations (
    number INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE
) STRICT;

CREATE TABLE participants (
    conversation INTEGER NOT NULL REFERENCES conversations (number),
    agent_id TEXT NOT NULL REFERENCES agents (id),
    -- The number of the last Message it was given. It only moves forward.
    read_position INTEGER NOT NULL DEFAULT 0 CHECK (read_position >= 0),
    PRIMARY KEY (conversation, agent_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX participants_by_agent ON participants (agent_id);

CREATE TRIGGER read_positions_only_move_forward
BEFORE UPDATE OF read_position ON participants WHEN new.read_position < old.read_position
BEGIN
    SELECT raise(ABORT, 'a Read Position only moves forward');
END;

CREATE TABLE messages (
    id TEXT PRIMARY KEY NOT NULL,
    conversation INTEGER NOT NULL,
    number INTEGER NOT NULL CHECK (number >= 1),
    sender TEXT NOT NULL,
    session INTEGER NOT NULL REFERENCES sessions (id),
    body TEXT NOT NULL CHECK (length(CAST(body AS BLOB)) BETWEEN 1 AND 16384),
    sent_at INTEGER NOT NULL,
    -- What its sender had unread in the Conversation, as it was told.
    sender_unread INTEGER NOT NULL,
    UNIQUE (conversation, number),
    UNIQUE (id, conversation),
    FOREIGN KEY (conversation, sender) REFERENCES participants (conversation, agent_id)
) STRICT;

CREATE TABLE recipients (
    message TEXT NOT NULL,
    conversation INTEGER NOT NULL,
    agent_id TEXT NOT NULL,
    PRIMARY KEY (message, agent_id),
    FOREIGN KEY (message, conversation) REFERENCES messages (id, conversation),
    FOREIGN KEY (conversation, agent_id) REFERENCES participants (conversation, agent_id)
) STRICT, WITHOUT ROWID;

-- This release has two Participants per Conversation and one Recipient per Message, who is not
-- its sender. Only these triggers and the code that sends know that.
CREATE TRIGGER conversations_have_at_most_two_participants
BEFORE INSERT ON participants
WHEN (SELECT count(*) FROM participants WHERE conversation = new.conversation) >= 2
BEGIN
    SELECT raise(ABORT, 'a Conversation has two Participants');
END;

CREATE TRIGGER conversations_have_two_participants
BEFORE INSERT ON messages
WHEN (SELECT count(*) FROM participants WHERE conversation = new.conversation) <> 2
BEGIN
    SELECT raise(ABORT, 'a Conversation has two Participants');
END;

CREATE TRIGGER messages_have_one_recipient
BEFORE INSERT ON recipients
WHEN EXISTS (SELECT 1 FROM recipients WHERE message = new.message)
    OR new.agent_id = (SELECT sender FROM messages WHERE id = new.message)
BEGIN
    SELECT raise(ABORT, 'a Message has one Recipient, who is not its sender');
END;
