//! Spawns on their way: the Child is stored before it is launched, and hidden until it may run.
use super::{
    Abort, Store,
    agents::{self, Acting, Recipient},
    conversations,
    messages::New,
    no_randomness,
    registration::{self, Claim},
    spawns,
};
use crate::{
    call::Kind,
    clock,
    failure::{Failure, Word},
    identity::{Session, SessionId},
    ids,
    name::Name,
    reference::MessageRef,
    wire::{
        agents::HowBegan,
        spawn::{Given, Instructions, Parent, Place, Spawn, SpawnResult, Spawned, Why},
    },
};
use rusqlite::{OptionalExtension, Transaction};

/// A Spawn that was asked for.
pub(crate) enum Begun {
    /// It is stored now, and to be launched.
    Now(Launch),
    /// An earlier attempt stored it, and launches it.
    Before,
}

/// What launching a Child takes, beside what was asked for.
pub(crate) struct Launch {
    pub(crate) name: String,
    /// The Session chosen for it.
    pub(crate) session: String,
    /// The Name of its Parent, if that is an Agent.
    pub(crate) parent: Option<String>,
    /// Its Instructions, if they are a Message.
    pub(crate) message: Option<MessageRef>,
}

/// Identifiers made outside the transaction.
struct NewIds {
    child: String,
    session: String,
    conversation: String,
    message: String,
}

impl NewIds {
    fn make() -> Result<Self, Failure> {
        let id = || ids::uuid().map_err(no_randomness);
        Ok(Self {
            child: id()?,
            session: id()?,
            conversation: id()?,
            message: id()?,
        })
    }
}

impl Store {
    /// Whether an earlier attempt stored this Spawn. One that comes with other content is refused.
    pub(crate) fn has_spawn(&self, request: &Spawn) -> Result<bool, Failure> {
        self.parents_command(request, clock::now(), |transaction, parent| {
            stored(transaction, request, parent.as_ref())
        })
    }

    /// Stores a Child with its Instructions, hidden.
    pub(crate) fn begin_spawn(&self, request: &Spawn) -> Result<Begun, Failure> {
        let wanted = request.name.as_deref().map(Name::parse).transpose()?;
        let ids = NewIds::make()?;
        let now = clock::now();
        let begun = self.parents_command(request, now, |transaction, parent| {
            if stored(transaction, request, parent.as_ref())? {
                return Ok(Begun::Before);
            }
            let (name, replaces) = match wanted {
                Some(name) if request.replace => {
                    let old = registration::replaceable(transaction, &name, unused)?;
                    (name, Some(old))
                }
                wanted => {
                    let name = registration::unheld(transaction, request.vendor, wanted)?;
                    (name, None)
                }
            };
            if let Some(parent) = &parent
                && replaces.as_ref() == Some(&parent.agent)
            {
                return Err(Failure::refused(format!(
                    "you are {name}, and a Child does not replace its Parent."
                ))
                .into());
            }
            let replaces = replaces.as_deref();
            insert(transaction, request, &ids, parent, &name, replaces, now).map(Begun::Now)
        })?;
        if let Begun::Now(launch) = &begun {
            tracing::info!(
                spawn = request.id,
                agent = ids.child,
                name = launch.name,
                vendor = request.vendor.as_str(),
                bytes = request.instructions.as_str().len(),
                "spawning"
            );
        }
        Ok(begun)
    }

    /// Runs a command of the Parent, and finds it unless it is the Operator.
    fn parents_command<T>(
        &self,
        request: &Spawn,
        now: i64,
        command: impl FnOnce(&Transaction<'_>, Option<Acting>) -> Result<T, Abort>,
    ) -> Result<T, Failure> {
        match &request.parent {
            Parent::Agent { session, .. } => self.command(session, now, |transaction| {
                let parent = agents::registered(transaction, session, now)?;
                command(transaction, Some(parent))
            }),
            Parent::Operator => self.write(|transaction| command(transaction, None)),
        }
    }

    /// Records the tab, before anything is launched in it.
    pub(crate) fn opened(&self, spawn: &str, place: &Place) -> Result<(), Failure> {
        self.write(|transaction| {
            transaction.execute(
                "UPDATE spawns SET tab = ?2, pane = ?3 WHERE id = ?1",
                (spawn, &place.tab, &place.pane),
            )?;
            Ok(())
        })
    }

    /// Hides a Child no more, since herdr accepted to start it.
    pub(crate) fn accepted(&self, spawn: &str) -> Result<(), Failure> {
        self.write(|transaction| Ok(spawns::show(transaction, spawn, clock::now())?))
    }

    /// Ends a Spawn as uncertain, unless the Child was seen meanwhile.
    pub(crate) fn give_up(&self, spawn: &str, why: Why) -> Result<(), Failure> {
        self.end_as_uncertain(Some(spawn), why).map(drop)
    }

    /// Ends as uncertain what a daemon left behind that stopped midway.
    pub(crate) fn give_up_interrupted(&self) -> Result<(), Failure> {
        let interrupted = self.end_as_uncertain(None, Why::Interrupted)?;
        if interrupted > 0 {
            tracing::warn!(spawns = interrupted, "interrupted, so uncertain");
        }
        Ok(())
    }

    fn end_as_uncertain(&self, spawn: Option<&str>, why: Why) -> Result<usize, Failure> {
        let now = clock::now();
        self.write(|transaction| {
            let pending = transaction
                .prepare("SELECT id FROM spawns WHERE result IS NULL AND (?1 IS NULL OR id = ?1)")?
                .query_map([spawn], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            for spawn in &pending {
                spawns::show(transaction, spawn, now)?;
                transaction.execute(
                    "UPDATE spawns SET result = 'uncertain', result_at = ?2, why = ?3
                     WHERE id = ?1",
                    (spawn, now, why.as_str()),
                )?;
            }
            Ok(pending.len())
        })
    }

    /// Ends a Spawn that launched nothing, and removes everything but what an attempt that comes
    /// again is told. Nothing is removed if the Child is hidden no more.
    pub(crate) fn fail(&self, spawn: &str, failure: &Failure) -> Result<(), Failure> {
        let failed = self.write(|transaction| {
            let failed = transaction.execute(
                "INSERT INTO failed_spawns (id, name, parent, vendor, directory, herdr_socket,
                     workspace, failed_at, message, next)
                 SELECT spawns.id, name, parent, vendor, directory, herdr_socket, workspace,
                     ?2, ?3, ?4
                 FROM spawns JOIN agents ON agents.id = child
                 WHERE spawns.id = ?1 AND shown_at IS NULL",
                (spawn, clock::now(), &failure.message, &failure.next),
            )?;
            if failed == 0 {
                return Ok(false);
            }
            remove(transaction, spawn)?;
            Ok(true)
        })?;
        if failed {
            tracing::info!(spawn, "failed, and removed");
        }
        Ok(())
    }

    /// What became of a Spawn, once that is known.
    pub(crate) fn outcome(&self, spawn: &str) -> Result<Option<Result<Spawned, Failure>>, Failure> {
        self.read(|transaction| {
            let failed = transaction
                .query_row(
                    "SELECT message, next FROM failed_spawns WHERE id = ?1",
                    [spawn],
                    |row| {
                        Ok(Failure {
                            word: Word::Failed,
                            message: row.get(0)?,
                            next: row.get(1)?,
                        })
                    },
                )
                .optional()?;
            if let Some(failed) = failed {
                return Ok(Some(Err(failed)));
            }
            Ok(transaction
                .query_row(
                    "SELECT name, result, tab, pane, messages.conversation, number, why FROM spawns
                     JOIN agents ON agents.id = child
                     LEFT JOIN messages ON messages.id = message
                     WHERE spawns.id = ?1 AND result IS NOT NULL",
                    [spawn],
                    |row| {
                        Ok(Ok(Spawned {
                            name: row.get(0)?,
                            result: agents::parsed(row, 1, SpawnResult::parse)?,
                            place: spawns::place(row, 2)?,
                            message: spawns::message(row, 4)?,
                            why: spawns::why(row, 1, 6)?,
                        }))
                    },
                )
                .optional()?)
        })
    }

    /// What the Operator told an Agent to do at its Spawn.
    pub(crate) fn instructions(&self, request: &Instructions) -> Result<Given, Failure> {
        let now = clock::now();
        self.command(&request.session, now, |transaction| {
            let child = agents::registered(transaction, &request.session, now)?;
            let found = transaction
                .query_row(
                    "SELECT instructions, began_at, messages.conversation, number FROM spawns
                     LEFT JOIN messages ON messages.id = message WHERE child = ?1",
                    [&child.agent],
                    |row| {
                        Ok((
                            row.get::<_, Option<String>>(0)?,
                            row.get(1)?,
                            spawns::message(row, 2)?,
                        ))
                    },
                )
                .optional()?;
            match found {
                Some((Some(instructions), at, _)) => Ok(Given { instructions, at }),
                Some((None, _, Some(message))) => Err(Failure::refused(format!(
                    "the Instructions of {} are {message}.",
                    child.name
                ))
                .next(format!("broker read {}", message.conversation))
                .into()),
                Some((None, _, None)) | None => {
                    Err(Failure::refused(format!("{} was not spawned.", child.name)).into())
                }
            }
        })
    }
}

/// Refuses to replace the holder of a Name that nobody holds.
fn unused(name: &Name) -> Failure {
    Failure::refused(format!(
        "nobody is called {name}. To use that Name, spawn without --replace."
    ))
}

/// Whether a Spawn with this UUID is stored. It must be the same one.
fn stored(
    transaction: &Transaction<'_>,
    request: &Spawn,
    parent: Option<&Acting>,
) -> Result<bool, Abort> {
    let same: Option<bool> = transaction
        .query_row(
            "SELECT parent IS ?2 AND spawns.vendor = ?3 AND spawns.directory = ?4
                 AND arguments = ?5 AND account = ?6 AND spawns.herdr_socket = ?7
                 AND workspace = ?8 AND coalesce(instructions, body) = ?9
                 AND (?10 IS NULL OR name = ?10) AND (replaces IS NOT NULL) = ?11
                 AND kind IS ?12
             FROM spawns JOIN agents ON agents.id = child
             LEFT JOIN messages ON messages.id = message
             WHERE spawns.id = ?1",
            (
                &request.id,
                parent.map(|parent| &parent.agent),
                request.vendor.as_str(),
                &request.directory,
                arguments(request),
                &request.account.directory,
                &request.herdr,
                &request.workspace,
                request.instructions.as_str(),
                &request.name,
                request.replace,
                match request.parent {
                    Parent::Agent { reply: true, .. } => Some("request"),
                    Parent::Agent { reply: false, .. } => Some("message"),
                    Parent::Operator => None,
                },
            ),
            |row| row.get(0),
        )
        .optional()?;
    let same = match same {
        Some(same) => Some(same),
        None => failed(transaction, request, parent)?,
    };
    match same {
        Some(false) => {
            Err(Failure::refused("this Spawn is already stored with other content.").into())
        }
        Some(true) => Ok(true),
        None => Ok(false),
    }
}

/// Whether a Spawn that failed under this UUID is the same one, as far as it is kept.
fn failed(
    transaction: &Transaction<'_>,
    request: &Spawn,
    parent: Option<&Acting>,
) -> rusqlite::Result<Option<bool>> {
    transaction
        .query_row(
            "SELECT parent IS ?2 AND vendor = ?3 AND directory = ?4 AND herdr_socket = ?5
                 AND workspace = ?6 AND (?7 IS NULL OR name = ?7)
             FROM failed_spawns WHERE id = ?1",
            (
                &request.id,
                parent.map(|parent| &parent.agent),
                request.vendor.as_str(),
                &request.directory,
                &request.herdr,
                &request.workspace,
                &request.name,
            ),
            |row| row.get(0),
        )
        .optional()
}

/// Removes a Spawn and everything stored for it. Its Child is hidden, so that the Conversation
/// has no other Message, and nothing else refers to either.
fn remove(transaction: &Transaction<'_>, spawn: &str) -> rusqlite::Result<()> {
    let (child, message): (String, Option<String>) = transaction.query_row(
        "DELETE FROM spawns WHERE id = ?1 RETURNING child, message",
        [spawn],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )?;
    if let Some(message) = message {
        transaction.execute("DELETE FROM recipients WHERE message = ?1", [&message])?;
        let conversation: i64 = transaction.query_row(
            "DELETE FROM messages WHERE id = ?1 RETURNING conversation",
            [&message],
            |row| row.get(0),
        )?;
        for statement in [
            "DELETE FROM participants WHERE conversation = ?1",
            "DELETE FROM conversations WHERE number = ?1",
        ] {
            transaction.execute(statement, [conversation])?;
        }
    }
    for statement in [
        "DELETE FROM sessions WHERE agent_id = ?1",
        "DELETE FROM agents WHERE id = ?1",
    ] {
        transaction.execute(statement, [&child])?;
    }
    Ok(())
}

fn arguments(request: &Spawn) -> String {
    serde_json::Value::from(request.arguments.clone()).to_string()
}

fn insert(
    transaction: &Transaction<'_>,
    request: &Spawn,
    ids: &NewIds,
    parent: Option<Acting>,
    name: &Name,
    replaces: Option<&str>,
    now: i64,
) -> Result<Launch, Abort> {
    let claim = match replaces {
        Some(_) => Claim::Reserves,
        None => Claim::Holds,
    };
    registration::create(transaction, &ids.child, name, claim)?;
    let session = Session {
        vendor: request.vendor,
        id: SessionId::try_from(ids.session.clone()).map_err(Failure::refused)?,
        herdr: Some(request.herdr.clone()),
    };
    registration::begin(
        transaction,
        &ids.child,
        &session,
        &request.directory,
        HowBegan::Spawn,
        now,
    )?;
    let session = transaction.last_insert_rowid();
    let mut message = None;
    if let (Some(parent), Parent::Agent { reply, .. }) = (&parent, &request.parent) {
        let conversation =
            conversations::open(transaction, &ids.conversation, [&parent.agent, &ids.child])?;
        let reference = MessageRef {
            conversation,
            number: 1,
        };
        New {
            id: &ids.message,
            message: reference,
            kind: if *reply { Kind::Request } else { Kind::Message },
            sender: parent,
            recipient: &Recipient {
                agent: ids.child.clone(),
                name: name.to_string(),
                has_session: true,
            },
            body: &request.instructions,
            sent_at: now,
            unread: 0,
        }
        .insert(transaction)?;
        message = Some(reference);
    }
    transaction.execute(
        "INSERT INTO spawns
             (id, child, session, parent, parent_session, vendor, directory, arguments, account,
              herdr_socket, workspace, message, instructions, began_at,
              replaces)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)",
        (
            &request.id,
            &ids.child,
            session,
            parent.as_ref().map(|parent| &parent.agent),
            parent.as_ref().map(|parent| parent.session),
            request.vendor.as_str(),
            &request.directory,
            arguments(request),
            &request.account.directory,
            &request.herdr,
            &request.workspace,
            parent.as_ref().map(|_| &ids.message),
            parent.is_none().then(|| request.instructions.as_str()),
            now,
            replaces,
        ),
    )?;
    Ok(Launch {
        name: name.to_string(),
        session: ids.session.clone(),
        parent: parent.map(|parent| parent.name),
        message,
    })
}
