//! What a wait returns on. Looking moves and stores nothing.
use super::{
    Abort, Store, agents, calls, conversations,
    messages::{self, KIND},
    sightings::{self, SIGHTING},
};
use crate::{
    call::{Kind, Outcome},
    clock,
    failure::Failure,
    identity::Session,
    reference::{ConversationRef, MessageRef, Reference},
    wire::{
        sighting::Sighting,
        wait::{Arrival, Awaited, Problem, Waited, WhatProblem},
    },
};
use rusqlite::{OptionalExtension, Transaction};

impl Store {
    /// Finds the Agent that begins to wait, and refuses what it cannot wait on. Only this counts
    /// as its Session being seen.
    pub(crate) fn begin_waiting(
        &self,
        session: &Session,
        targets: &[Reference],
    ) -> Result<String, Failure> {
        let now = clock::now();
        self.command(session, now, |transaction| {
            let acting = agents::registered(transaction, session, now)?;
            for target in targets {
                check_target(transaction, *target, &acting.agent)?;
            }
            Ok(acting.agent)
        })
    }

    /// Looks whether a wait has something to return, as it has at the latest when its time is over.
    /// Everything is found in one state of the database, so that a Reply or an unread Message wins
    /// over every problem that came after it.
    pub(crate) fn look(
        &self,
        session: &Session,
        agent: &str,
        targets: &[Reference],
        over: bool,
    ) -> Result<Option<Waited>, Failure> {
        self.read(|transaction| {
            agents::still_acting(transaction, session, agent)?;
            let found = if targets.is_empty() {
                anything(transaction, agent)?
            } else {
                on_targets(transaction, agent, targets)?
            };
            Ok(if !found.arrivals.is_empty() {
                Some(Waited::Arrived(found.arrivals))
            } else if !found.problems.is_empty() && !targets.is_empty() {
                Some(Waited::Problems(found.problems))
            } else if over {
                Some(Waited::TimedOut {
                    problems: found.problems,
                    awaited: found.awaited,
                })
            } else {
                None
            })
        })
    }
}

#[derive(Default)]
struct Found {
    arrivals: Vec<Arrival>,
    problems: Vec<Problem>,
    awaited: Vec<Awaited>,
}

impl Found {
    /// Takes these too, unless another target already gave them.
    fn arrive(&mut self, arrivals: impl IntoIterator<Item = Arrival>) {
        for arrival in arrivals {
            if !self.arrivals.contains(&arrival) {
                self.arrivals.push(arrival);
            }
        }
    }

    fn unanswered(&mut self, call: Result<Awaited, Problem>) {
        match call {
            Ok(awaited) if !self.awaited.contains(&awaited) => self.awaited.push(awaited),
            Err(problem) if !self.problems.contains(&problem) => self.problems.push(problem),
            Ok(_) | Err(_) => {}
        }
    }
}

fn anything(transaction: &Transaction<'_>, agent: &str) -> Result<Found, Abort> {
    let mut found = Found::default();
    found.arrive(unread(transaction, agent, None)?);
    for call in calls::awaited(transaction, agent)? {
        let request = messages::find(transaction, call.request)?;
        found
            .problems
            .extend(unanswered(transaction, call.request, &request.id)?.err());
    }
    Ok(found)
}

fn on_targets(
    transaction: &Transaction<'_>,
    agent: &str,
    targets: &[Reference],
) -> Result<Found, Abort> {
    let mut found = Found::default();
    for target in targets {
        match check_target(transaction, *target, agent)? {
            Target::Conversation(conversation) => {
                found.arrive(unread(transaction, agent, Some(conversation))?);
            }
            Target::Request { reference, id } => {
                let conversation = reference.conversation;
                let position = conversations::position(transaction, conversation, agent)?;
                let reply = reply(transaction, reference, &id)?;
                found.arrive(reply.filter(|reply| reply.0.number <= position).map(
                    |(reply, outcome)| Arrival::Settled {
                        request: reference,
                        reply,
                        outcome,
                    },
                ));
                found.arrive(unread(transaction, agent, Some(conversation))?);
                if reply.is_none() {
                    found.unanswered(unanswered(transaction, reference, &id)?);
                }
            }
        }
    }
    Ok(found)
}

enum Target {
    Conversation(ConversationRef),
    Request {
        reference: MessageRef,
        /// The Message's UUID.
        id: String,
    },
}

/// Refuses anything but the caller's own Requests and Conversations.
fn check_target(
    transaction: &Transaction<'_>,
    target: Reference,
    agent: &str,
) -> Result<Target, Abort> {
    let conversation = match target {
        Reference::Conversation(conversation) => conversation,
        Reference::Message(message) => message.conversation,
    };
    conversations::last(transaction, conversation)?;
    conversations::position(transaction, conversation, agent)?;
    let reference = match target {
        Reference::Conversation(_) => return Ok(Target::Conversation(conversation)),
        Reference::Message(message) => message,
    };
    let found = messages::find(transaction, reference)?;
    let refusal = if found.kind != Kind::Request {
        format!("{reference} is not a Request.")
    } else if found.sender != agent {
        format!("{reference} is a Request you received, and only its sender waits on it.")
    } else {
        return Ok(Target::Request {
            reference,
            id: found.id,
        });
    };
    Err(Failure::refused(refusal)
        .next(format!(
            "to wait for mail in {conversation}, broker wait {conversation}"
        ))
        .into())
}

/// What an Agent has unread, in one Conversation or in all.
fn unread(
    transaction: &Transaction<'_>,
    agent: &str,
    conversation: Option<ConversationRef>,
) -> rusqlite::Result<Vec<Arrival>> {
    transaction
        .prepare(&format!(
            "SELECT messages.conversation, number, name, {KIND} FROM participants
             JOIN messages ON messages.conversation = participants.conversation
                 AND number > read_position AND sender <> participants.agent_id
             JOIN agents ON agents.id = sender
             WHERE participants.agent_id = ?1 AND (?2 IS NULL OR messages.conversation = ?2)
             ORDER BY messages.conversation, number"
        ))?
        .query_map((agent, conversation.map(|found| found.0)), |row| {
            let conversation = ConversationRef(row.get(0)?);
            Ok(Arrival::Unread {
                message: MessageRef {
                    conversation,
                    number: row.get(1)?,
                },
                sender: row.get(2)?,
                kind: messages::kind(row, 3, conversation)?,
            })
        })?
        .collect()
}

/// The Reply that settled a Request.
fn reply(
    transaction: &Transaction<'_>,
    request: MessageRef,
    id: &str,
) -> rusqlite::Result<Option<(MessageRef, Outcome)>> {
    transaction
        .query_row(
            "SELECT number, outcome FROM messages WHERE answers = ?1",
            [id],
            |row| {
                let reply = MessageRef {
                    conversation: request.conversation,
                    number: row.get(0)?,
                };
                Ok((reply, agents::parsed(row, 1, Outcome::parse)?))
            },
        )
        .optional()
}

/// Whether the Recipient of a Request that has no Reply can still give one.
fn unanswered(
    transaction: &Transaction<'_>,
    request: MessageRef,
    id: &str,
) -> rusqlite::Result<Result<Awaited, Problem>> {
    transaction.query_row(
        &format!(
            "SELECT agents.name, agents.retired_at, current.last_seen_at,
             (SELECT others.name FROM sessions AS latest
              JOIN sessions AS acting ON acting.vendor = latest.vendor
                  AND acting.session_id = latest.session_id AND acting.ended_at IS NULL
              JOIN agents AS others ON others.id = acting.agent_id
              WHERE latest.id = (SELECT max(id) FROM sessions WHERE agent_id = agents.id)),
             {SIGHTING}
         FROM recipients
         JOIN agents ON agents.id = recipients.agent_id
         LEFT JOIN sessions AS current
             ON current.agent_id = agents.id AND current.ended_at IS NULL
         WHERE recipients.message = ?1"
        ),
        [id],
        |row| {
            let recipient = row.get(0)?;
            let what = match (row.get(1)?, row.get(2)?) {
                (Some(at), _) => WhatProblem::Retired { at },
                (None, None) => WhatProblem::NoSession {
                    acts_as: row.get(3)?,
                },
                (None, Some(last_seen)) => match sightings::sighting(row, 4)? {
                    Sighting::Ended { last_seen } => WhatProblem::Ended { last_seen },
                    sighting => {
                        return Ok(Ok(Awaited {
                            request,
                            recipient,
                            last_seen,
                            sighting,
                        }));
                    }
                },
            };
            Ok(Err(Problem {
                request,
                recipient,
                what,
            }))
        },
    )
}
