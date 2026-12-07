use forge_records_app::Workspace;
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
    #[method(name = "add")]
    async fn add(&self, request: WorkspaceIdRequest) -> RpcResult<WorkspaceResponse>;
    /// The Workspace, or `unknown-workspace`.
    #[method(name = "get")]
    async fn get(&self, request: WorkspaceIdRequest) -> RpcResult<WorkspaceResponse>;
    #[method(name = "list")]
    async fn list(&self) -> RpcResult<WorkspaceListResponse>;
    #[method(name = "remove")]
    async fn remove(&self, request: WorkspaceIdRequest) -> RpcResult<()>;
}
