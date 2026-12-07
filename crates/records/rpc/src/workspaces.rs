use forge_records_app::{Added, Workspace};
use jsonrpsee::{core::RpcResult, proc_macros::rpc};
use serde::{Deserialize, Serialize};

/// A Workspace: its Workspace Id, and nothing else.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceResponse {
    pub id: String,
}
impl From<Workspace> for WorkspaceResponse {
    fn from(value: Workspace) -> Self {
        Self { id: value.id }
    }
}
/// A Workspace just registered. `added` is false when the same id was registered already.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceAddedResponse {
    pub id: String,
    pub added: bool,
}
impl From<Added<Workspace>> for WorkspaceAddedResponse {
    fn from(value: Added<Workspace>) -> Self {
        Self {
            id: value.item.id,
            added: value.added,
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceIdRequest {
    pub id: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorkspaceListResponse {
    pub workspaces: Vec<WorkspaceResponse>,
}
/// Workspaces by id. None of these needs a selected Workspace.
#[rpc(client, server, namespace = "workspace")]
pub trait WorkspaceApi {
    /// Registers the id; a repeat answers `added: false`.
    #[method(name = "add")]
    async fn add(&self, request: WorkspaceIdRequest) -> RpcResult<WorkspaceAddedResponse>;
    /// The Workspace, or `unknown-workspace`.
    #[method(name = "get")]
    async fn get(&self, request: WorkspaceIdRequest) -> RpcResult<WorkspaceResponse>;
    #[method(name = "list")]
    async fn list(&self) -> RpcResult<WorkspaceListResponse>;
    #[method(name = "remove")]
    async fn remove(&self, request: WorkspaceIdRequest) -> RpcResult<()>;
}
