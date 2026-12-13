//! The Index.
use super::{Operation, memory::ListedMemory};
use crate::ids::ProjectId;
use serde::{Deserialize, Serialize};

/// Asks for the Index of these Projects and of what applies everywhere. The daemon checks the ids.
#[derive(Deserialize, Serialize)]
pub(crate) struct ShowIndex {
    pub(crate) projects: Vec<String>,
}

impl Operation for ShowIndex {
    const PATH: &'static str = "/index";
    type Answer = Index;
}

/// The Index, both as text and as data. The length of the text decides which Memories are left
/// out, so both come from the daemon.
#[derive(Deserialize, Serialize)]
pub(crate) struct Index {
    pub(crate) text: String,
    pub(crate) selection: Selection,
}

/// What the Index shows and what it only counts. Printed with `--json` as it is here.
#[derive(Deserialize, Serialize)]
pub(crate) struct Selection {
    /// In the order of the text.
    pub(crate) memories: Vec<ListedMemory>,
    /// How many current Memories were left out to keep the text short.
    pub(crate) omitted: usize,
    /// How many Promotion Candidates and Stale Memories there are in scope, shown or not.
    pub(crate) candidates: usize,
    pub(crate) stale: usize,
    /// Every requested Project that is not registered.
    pub(crate) unregistered: Vec<ProjectId>,
}
