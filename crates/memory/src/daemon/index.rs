//! The Index.
use super::{Shared, memories::listed};
use crate::{
    failure::Failure,
    ids::ProjectId,
    index::{Index, Requested},
    wire::index::{self as wire, Selection, ShowIndex},
};

pub(super) fn index(shared: &Shared, request: &ShowIndex) -> Result<wire::Index, Failure> {
    let mut projects: Vec<ProjectId> = Vec::new();
    for id in &request.projects {
        let id = ProjectId::parse(id)?;
        if !projects.contains(&id) {
            projects.push(id);
        }
    }
    let now = shared.clock.now()?;
    // Before the Projects, so that a Project registered in between is not named as missing while
    // its Memories are shown.
    let memories = shared.store.memories()?;
    let all = shared.store.projects()?;
    let (registered, unregistered) = projects.into_iter().partition(|id| all.contains(id));
    let requested = Requested {
        registered,
        unregistered,
    };
    let index = Index::new(memories, &requested, now);
    Ok(wire::Index {
        text: index.text,
        selection: Selection {
            memories: index
                .shown
                .into_iter()
                .map(|memory| listed(memory, now))
                .collect(),
            omitted: index.omitted,
            candidates: index.candidates,
            stale: index.stale,
            unregistered: requested.unregistered,
        },
    })
}
