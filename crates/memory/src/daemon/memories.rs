//! Adding Memories, and showing, listing and confirming them.
use super::Shared;
use crate::{
    failure::Failure,
    ids::ProjectId,
    memory::{Author, Body, Memory, NewMemory, Summary},
    wire::memory::{
        self as wire, AddMemory, ConfirmMemory, Described, ListMemories, ListedMemory, ScopeFilter,
        ShowMemories,
    },
};

pub(super) fn add(shared: &Shared, request: &AddMemory) -> Result<wire::Memory, Failure> {
    let new = NewMemory {
        summary: Summary::parse(&request.summary)?,
        body: match &request.body {
            Some(body) => Body::parse(body.clone().into_bytes())?,
            None => None,
        },
        project_scope: request
            .project_scope
            .iter()
            .map(|id| ProjectId::parse(id))
            .collect::<Result<_, _>>()?,
        author: author(request.author.as_deref())?,
    };
    let now = shared.clock.now()?;
    let added = shared.store.add_memory(&new, now)?;
    tracing::info!(memory = added.id, "memory added");
    Ok(whole(added, now))
}

pub(super) fn show(shared: &Shared, request: &ShowMemories) -> Result<Vec<wire::Memory>, Failure> {
    let now = shared.clock.now()?;
    let memories = shared.store.memories_of(&request.ids)?;
    Ok(memories
        .into_iter()
        .map(|memory| whole(memory, now))
        .collect())
}

pub(super) fn list(shared: &Shared, request: &ListMemories) -> Result<Vec<ListedMemory>, Failure> {
    let project = match &request.scope {
        Some(ScopeFilter::Project(id)) => {
            let id = ProjectId::parse(id)?;
            shared.store.check_project(&id)?;
            Some(id)
        }
        Some(ScopeFilter::Everywhere) | None => None,
    };
    let now = shared.clock.now()?;
    let passes = |memory: &Memory| {
        let scope = &memory.project_scope;
        (match (&request.scope, &project) {
            (None, _) => true,
            (Some(_), Some(project)) => scope.contains(project),
            (Some(_), None) => scope.is_empty(),
        }) && request.state.is_none_or(|state| memory.state(now) == state)
            && request
                .text
                .as_ref()
                .is_none_or(|text| memory.mentions(text))
    };
    let memories = shared.store.memories()?;
    Ok(memories
        .into_iter()
        .filter(passes)
        .map(|memory| listed(memory, now))
        .collect())
}

pub(super) fn confirm(shared: &Shared, request: &ConfirmMemory) -> Result<wire::Memory, Failure> {
    let author = author(request.author.as_deref())?;
    let now = shared.clock.now()?;
    let confirmed = shared
        .store
        .confirm_memory(request.id, author.as_ref(), now)?;
    tracing::info!(memory = confirmed.id, "memory confirmed");
    Ok(whole(confirmed, now))
}

fn author(given: Option<&str>) -> Result<Option<Author>, Failure> {
    given.map(Author::parse).transpose()
}

/// A whole Memory as the answers give it, with the state it has now.
fn whole(mut memory: Memory, now: i64) -> wire::Memory {
    wire::Memory {
        body: memory.body.take(),
        described: described(memory, now),
    }
}

/// A Memory as lists give it, with the state it has now.
pub(super) fn listed(memory: Memory, now: i64) -> ListedMemory {
    ListedMemory {
        has_body: memory.body.is_some(),
        described: described(memory, now),
    }
}

fn described(memory: Memory, now: i64) -> Described {
    Described {
        state: memory.state(now),
        id: memory.id,
        summary: memory.summary,
        project_scope: memory.project_scope,
        author: memory.author,
        created: memory.created,
        written: memory.written,
        confirmations: memory.confirmations,
    }
}
