-- Schema 3 to 4: Notice Positions, of which there are none yet, so that each Session's first Notice
-- covers its whole unread backlog.
CREATE TABLE notice_positions (
    participant_id TEXT NOT NULL,
    conversation INTEGER NOT NULL,
    -- The vendor's Session, also where the Participant is a token holder's.
    vendor TEXT NOT NULL CHECK (vendor IN ('claude', 'pi')),
    session_id TEXT NOT NULL,
    -- The number of the last Message it was told of. It only moves forward.
    position INTEGER NOT NULL CHECK (position >= 1),
    PRIMARY KEY (participant_id, conversation, vendor, session_id),
    FOREIGN KEY (conversation, participant_id) REFERENCES conversation_participants (conversation, participant_id)
) STRICT, WITHOUT ROWID;

CREATE TRIGGER notice_positions_only_move_forward
BEFORE UPDATE OF position ON notice_positions WHEN new.position < old.position
BEGIN
    SELECT raise(ABORT, 'a Notice Position only moves forward');
END;
