//! Spawns on their way: the Child is stored before it is started, and hidden until it may run.
use super::{
    Abort, Store,
    agents::{self, Acting, Recipient},
    conversations,
    messages::New,
    no_randomness,
    registration::{self, Claim},
    spawns::{self, TabIs},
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
        spawn::{Given, Instructions, Parent, Place, Spawn, Spawned, Why},
    },
};
use rusqlite::{OptionalExtension, Transaction};
use sha2::{Digest, Sha256};

/// A Spawn that was asked for.
pub(crate) enum Begun {
    /// It is stored now, and to be started.
    Now(NewChild),
    /// An earlier attempt stored it, and starts it.
    Before,
}

/// What starting a Child takes, beside what was asked for.
pub(crate) struct NewChild {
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
    asked: String,
    child: String,
    session: String,
    message: String,
}

impl NewIds {
    fn make(request: &Spawn) -> Result<Self, Failure> {
        let id = || ids::uuid().map_err(no_randomness);
        Ok(Self {
            asked: asked(request)?,
            child: id()?,
            session: id()?,
            message: id()?,
        })
    }
}

impl Store {
    /// Whether an earlier attempt stored this Spawn. One that comes with other content is refused.
    pub(crate) fn has_spawn(&self, request: &Spawn) -> Result<bool, Failure> {
        let asked = asked(request)?;
        self.parents_command(request, clock::now()?, |transaction, parent| {
            stored(transaction, request, parent.as_ref(), &asked)
        })
    }

    /// Stores a Child with its Instructions, hidden.
    pub(crate) fn begin_spawn(&self, request: &Spawn) -> Result<Begun, Failure> {
        let wanted = request.name.as_deref().map(Name::parse).transpose()?;
        let ids = NewIds::make(request)?;
        let made_up = registration::make_up(request.vendor.into())?;
        let now = clock::now()?;
        let begun = self.parents_command(request, now, |transaction, parent| {
            if stored(transaction, request, parent.as_ref(), &ids.asked)? {
                return Ok(Begun::Before);
            }
            let (name, replaces) = match wanted {
                Some(name) if request.replace => {
                    let old = registration::replaceable(transaction, &name, unused)?;
                    (name, Some(old))
                }
                wanted => {
                    let name = registration::unheld(transaction, wanted, &made_up)?;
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
        if let Begun::Now(child) = &begun {
            tracing::info!(
                spawn = request.id,
                agent = ids.child,
                name = child.name,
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

    /// Records the tab, before the Child is started in it.
    pub(crate) fn opened(&self, spawn: &str, place: &Place) -> Result<(), Failure> {
        self.write(|transaction| {
            transaction.execute(
                "UPDATE spawns SET tab = ?2, pane = ?3 WHERE id = ?1",
                (spawn, &place.tab, &place.pane),
            )?;
            Ok(())
        })
    }

    /// Records how far a Spawn came. If that cannot be stored now, it is as soon as it can be: before
    /// whatever anyone does or looks at next.
    pub(crate) fn settle(&self, spawn: &str, step: Step) -> Result<(), Failure> {
        let stored = self.write(|transaction| step.store(transaction, spawn));
        if stored.is_ok() {
            tracing::info!(spawn, step = step.as_str(), "stored");
        } else {
            tracing::error!(spawn, step = step.as_str(), "not stored yet");
            self.owe(spawn, step);
        }
        stored
    }

    /// Ends as uncertain what a daemon left behind that stopped midway.
    pub(crate) fn give_up_interrupted(&self) -> Result<(), Failure> {
        let now = clock::now()?;
        let interrupted = self.write(|transaction| {
            let pending = transaction
                .prepare("SELECT id FROM spawns WHERE result IS NULL")?
                .query_map([], |row| row.get(0))?
                .collect::<rusqlite::Result<Vec<String>>>()?;
            for spawn in &pending {
                give_up(transaction, spawn, Why::Interrupted, now)?;
            }
            Ok(pending.len())
        })?;
        if interrupted > 0 {
            tracing::warn!(spawns = interrupted, "interrupted, so uncertain");
        }
        Ok(())
    }

    /// What became of a Spawn, once that is known.
    pub(crate) fn outcome(&self, spawn: &str) -> Result<Option<Result<Spawned, Failure>>, Failure> {
        self.read(|transaction| {
            if let Some(failed) = spawns::failed(transaction, spawn)? {
                return Ok(Some(Err(failed.failure())));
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
                            result: spawns::result(row, 1, 6)?,
                            place: spawns::place(row, 2)?,
                            message: spawns::message(row, 4)?,
                        }))
                    },
                )
                .optional()?)
        })
    }

    /// What the Operator told an Agent to do at its Spawn.
    pub(crate) fn instructions(&self, request: &Instructions) -> Result<Given, Failure> {
        let now = clock::now()?;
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
                .next(format!("forge-broker read {}", message.conversation))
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

/// Whether a Spawn with this UUID is stored, be it one that failed. It must be the same one.
fn stored(
    transaction: &Transaction<'_>,
    request: &Spawn,
    parent: Option<&Acting>,
    asked: &str,
) -> Result<bool, Abort> {
    let same: Option<bool> = transaction
        .query_row(
            "SELECT parent IS ?2 AND asked = ?3 FROM
                 (SELECT id, parent, asked FROM spawns
                  UNION ALL SELECT id, parent, asked FROM failed_spawns)
             WHERE id = ?1",
            (&request.id, parent.map(|parent| &parent.agent), asked),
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

/// A digest of everything that was asked. An attempt that comes again says it in the same words.
fn asked(request: &Spawn) -> Result<String, Failure> {
    let request = serde_json::to_vec(request).map_err(|error| {
        Failure::refused(format!("this Spawn cannot be told from others ({error})."))
    })?;
    Ok(format!("{:x}", Sha256::digest(request)))
}

/// How far a Spawn came, once herdr was asked.
pub(crate) enum Step {
    /// herdr accepted to start the Child, which is hidden no more.
    Accepted,
    /// It is given up on, unless the Child was seen meanwhile.
    Uncertain(Why),
    /// Nothing was started. Everything of it is removed but what an attempt that comes again is
    /// told, unless the Child is hidden no more.
    Failed {
        because: String,
        tab: Option<(Place, TabIs)>,
    },
}

impl Step {
    fn as_str(&self) -> &'static str {
        match self {
            Self::Accepted => "accepted",
            Self::Uncertain(_) => "uncertain",
            Self::Failed { .. } => "failed",
        }
    }

    /// Records it. Doing so again changes nothing.
    pub(super) fn store(&self, transaction: &Transaction<'_>, spawn: &str) -> Result<(), Abort> {
        let now = clock::now()?;
        match self {
            Self::Accepted => spawns::show(transaction, spawn, now)?,
            Self::Uncertain(why) => give_up(transaction, spawn, *why, now)?,
            Self::Failed { because, tab } => fail(transaction, spawn, because, tab.as_ref(), now)?,
        }
        Ok(())
    }
}

fn give_up(transaction: &Transaction<'_>, spawn: &str, why: Why, now: i64) -> rusqlite::Result<()> {
    let pending: bool = transaction.query_row(
        "SELECT EXISTS (SELECT 1 FROM spawns WHERE id = ?1 AND result IS NULL)",
        [spawn],
        |row| row.get(0),
    )?;
    if pending {
        spawns::show(transaction, spawn, now)?;
        transaction.execute(
            "UPDATE spawns SET result = 'uncertain', result_at = ?2, why = ?3 WHERE id = ?1",
            (spawn, now, why.as_str()),
        )?;
    }
    Ok(())
}

fn fail(
    transaction: &Transaction<'_>,
    spawn: &str,
    because: &str,
    tab: Option<&(Place, TabIs)>,
    now: i64,
) -> rusqlite::Result<()> {
    let failed = transaction.execute(
        "INSERT INTO failed_spawns (id, asked, name, replaces, parent, vendor, directory,
             herdr_socket, workspace, failed_at, because, tab, pane, tab_is)
         SELECT spawns.id, asked, name, replaces IS NOT NULL, parent, vendor, directory,
             herdr_socket, workspace, ?2, ?3, ?4, ?5, ?6
         FROM spawns JOIN agents ON agents.id = child
         WHERE spawns.id = ?1 AND shown_at IS NULL",
        (
            spawn,
            now,
            because,
            tab.map(|(place, _)| &place.tab),
            tab.map(|(place, _)| &place.pane),
            tab.map(|(_, is)| is.as_str()),
        ),
    )?;
    if failed > 0 {
        remove(transaction, spawn)?;
    }
    Ok(())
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
) -> Result<NewChild, Abort> {
    let claim = match replaces {
        Some(_) => Claim::Reserves,
        None => Claim::Holds,
    };
    registration::create(transaction, &ids.child, name, claim)?;
    let session = Session {
        vendor: request.vendor.into(),
        id: SessionId::try_from(ids.session.clone()).map_err(Failure::refused)?,
        herdr: Some(request.herdr.clone()),
    };
    let session = registration::begin(
        transaction,
        &ids.child,
        &session,
        &request.directory,
        HowBegan::Spawn,
        now,
    )?;
    let mut message = None;
    if let (Some(parent), Parent::Agent { reply, .. }) = (&parent, &request.parent) {
        let conversation = conversations::open(transaction, [&parent.agent, &ids.child])?;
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
              replaces, asked)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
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
            &ids.asked,
        ),
    )?;
    Ok(NewChild {
        name: name.to_string(),
        session: ids.session.clone(),
        parent: parent.map(|parent| parent.name),
        message,
    })
}
