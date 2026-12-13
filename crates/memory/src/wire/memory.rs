//! Adding Memories, and showing, listing, editing, confirming and removing them.
use super::Operation;
use crate::{
    ids::ProjectId,
    memory::{Confirmation, State},
};
use serde::{Deserialize, Serialize};

/// What every answer says of a Memory. It and the Memories around it are printed with `--json` as
/// they are here.
#[derive(Deserialize, Serialize)]
pub(crate) struct Described {
    pub(crate) id: i64,
    pub(crate) summary: String,
    pub(crate) project_scope: Vec<ProjectId>,
    pub(crate) author: Option<String>,
    pub(crate) state: State,
    pub(crate) created: i64,
    pub(crate) written: i64,
    pub(crate) confirmations: Vec<Confirmation>,
}

/// A whole Memory.
#[derive(Deserialize, Serialize)]
pub(crate) struct Memory {
    #[serde(flatten)]
    pub(crate) described: Described,
    pub(crate) body: Option<String>,
}

/// A Memory in a list, without its Body.
#[derive(Deserialize, Serialize)]
pub(crate) struct ListedMemory {
    #[serde(flatten)]
    pub(crate) described: Described,
    pub(crate) has_body: bool,
}

/// Adds a Memory. The daemon checks the text and the ids.
#[derive(Deserialize, Serialize)]
pub(crate) struct AddMemory {
    pub(crate) summary: String,
    pub(crate) body: Option<String>,
    /// Empty means everywhere.
    pub(crate) project_scope: Vec<String>,
    pub(crate) author: Option<String>,
}

impl Operation for AddMemory {
    const PATH: &'static str = "/add";
    type Answer = Memory;
}

/// Shows these Memories, in this order.
#[derive(Deserialize, Serialize)]
pub(crate) struct ShowMemories {
    pub(crate) ids: Vec<i64>,
}

impl Operation for ShowMemories {
    const PATH: &'static str = "/show";
    type Answer = Vec<Memory>;
}

/// Lists the Memories that pass every filter given, the most recently written or confirmed first.
#[derive(Deserialize, Serialize)]
pub(crate) struct ListMemories {
    pub(crate) scope: Option<ScopeFilter>,
    pub(crate) state: Option<State>,
    /// What the Summary or the Body holds, in any case.
    pub(crate) text: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(crate) enum ScopeFilter {
    /// The Project Scope names this Project. The daemon checks the id.
    Project(String),
    /// The Project Scope is empty.
    Everywhere,
}

impl Operation for ListMemories {
    const PATH: &'static str = "/list";
    type Answer = Vec<ListedMemory>;
}

/// Changes what is given of a Memory, and keeps the rest. The daemon checks the text and the ids.
#[derive(Deserialize, Serialize)]
pub(crate) struct EditMemory {
    pub(crate) id: i64,
    pub(crate) summary: Option<String>,
    pub(crate) body: BodyEdit,
    /// The whole new Project Scope. Empty means everywhere.
    pub(crate) project_scope: Option<Vec<String>>,
    /// Who writes the new text. Without new text it says nothing.
    pub(crate) author: Option<String>,
}

#[derive(Deserialize, Serialize)]
pub(crate) enum BodyEdit {
    Keep,
    Remove,
    Replace(String),
}

/// Printed with `--json` as it is here.
#[derive(Deserialize, Serialize)]
pub(crate) struct MemoryEdited {
    pub(crate) memory: Memory,
    pub(crate) previous: Memory,
    pub(crate) changed: bool,
}

impl Operation for EditMemory {
    const PATH: &'static str = "/edit";
    type Answer = MemoryEdited;
}

/// Confirms a Memory. The daemon checks the author.
#[derive(Deserialize, Serialize)]
pub(crate) struct ConfirmMemory {
    pub(crate) id: i64,
    pub(crate) author: Option<String>,
}

impl Operation for ConfirmMemory {
    const PATH: &'static str = "/confirm";
    type Answer = Memory;
}

/// Deletes a Memory, and answers with what it was.
#[derive(Deserialize, Serialize)]
pub(crate) struct RemoveMemory {
    pub(crate) id: i64,
}

impl Operation for RemoveMemory {
    const PATH: &'static str = "/remove";
    type Answer = Memory;
}
