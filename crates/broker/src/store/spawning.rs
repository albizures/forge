//! Spawns on their way: the Child is stored before it is launched, and hidden until it may run.
use super::{
    Abort, Store,
    agents::{self, Acting, Recipient},
    conversations,
    messages::New,
    no_randomness, registration, spawns,
};
use crate::{
    call::Kind,
    clock,
    failure::Failure,
    identity::{Session, SessionId},
    ids,
    name::Name,
    reference::MessageRef,
    wire::{
        agents::HowBegan,
        spawn::{Given, Instructions, Parent, Place, Spawn, SpawnResult, Spawned},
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
            let name = registration::unheld(transaction, request.vendor, wanted)?;
            insert(transaction, request, &ids, parent, &name, now).map(Begun::Now)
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
        self.write(|transaction| {
            transaction.execute(
                "UPDATE spawns SET shown_at = coalesce(shown_at, ?2) WHERE id = ?1",
                (spawn, clock::now()),
            )?;
            Ok(())
        })
    }

    /// Ends a Spawn as uncertain, unless the Child was seen meanwhile.
    pub(crate) fn give_up(&self, spawn: &str) -> Result<(), Failure> {
        self.end_as_uncertain(Some(spawn)).map(drop)
    }

    /// Ends as uncertain what a daemon left behind that stopped midway.
    pub(crate) fn give_up_interrupted(&self) -> Result<(), Failure> {
        let interrupted = self.end_as_uncertain(None)?;
        if interrupted > 0 {
            tracing::warn!(spawns = interrupted, "interrupted, so uncertain");
        }
        Ok(())
    }

    fn end_as_uncertain(&self, spawn: Option<&str>) -> Result<usize, Failure> {
        let now = clock::now();
        self.write(|transaction| {
            Ok(transaction.execute(
                "UPDATE spawns SET result = 'uncertain', result_at = ?2,
                     shown_at = coalesce(shown_at, ?2)
                 WHERE result IS NULL AND (?1 IS NULL OR id = ?1)",
                (spawn, now),
            )?)
        })
    }

    /// What became of a Spawn, once that is known.
    pub(crate) fn spawned(&self, spawn: &str) -> Result<Option<Spawned>, Failure> {
        self.read(|transaction| {
            Ok(transaction
                .query_row(
                    "SELECT name, result, tab, pane, messages.conversation, number FROM spawns
                     JOIN agents ON agents.id = child
                     LEFT JOIN messages ON messages.id = message
                     WHERE spawns.id = ?1 AND result IS NOT NULL",
                    [spawn],
                    |row| {
                        Ok(Spawned {
                            name: row.get(0)?,
                            result: agents::parsed(row, 1, SpawnResult::parse)?,
                            place: spawns::place(row, 2)?,
                            message: spawns::message(row, 4)?,
                        })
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
                 AND (?10 IS NULL OR name = ?10)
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
            ),
            |row| row.get(0),
        )
        .optional()?;
    match same {
        Some(false) => {
            Err(Failure::refused("this Spawn is already stored with other content.").into())
        }
        Some(true) => Ok(true),
        None => Ok(false),
    }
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
    now: i64,
) -> Result<Launch, Abort> {
    registration::create(transaction, &ids.child, name)?;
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
              herdr_socket, workspace, message, instructions, began_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)",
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
        ),
    )?;
    Ok(Launch {
        name: name.to_string(),
        session: ids.session.clone(),
        parent: parent.map(|parent| parent.name),
        message,
    })
}
