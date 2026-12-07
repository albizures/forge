use super::{Service, rpc_error};
use forge_records_rpc::{
    WorkspaceAddedResponse, WorkspaceApiServer, WorkspaceIdRequest, WorkspaceListResponse,
    WorkspaceResponse,
};
use jsonrpsee::core::RpcResult;
use jsonrpsee::core::async_trait;

#[async_trait]
impl WorkspaceApiServer for Service {
    async fn add(&self, request: WorkspaceIdRequest) -> RpcResult<WorkspaceAddedResponse> {
        self.application
            .create_workspace(&request.id)
            .map(Into::into)
            .map_err(rpc_error)
    }
    async fn get(&self, request: WorkspaceIdRequest) -> RpcResult<WorkspaceResponse> {
        self.application
            .workspace(&request.id)
            .map(Into::into)
            .map_err(rpc_error)
    }
    async fn list(&self) -> RpcResult<WorkspaceListResponse> {
        self.application
            .workspaces()
            .map(|values| WorkspaceListResponse {
                workspaces: values.into_iter().map(Into::into).collect(),
            })
            .map_err(rpc_error)
    }
    async fn remove(&self, request: WorkspaceIdRequest) -> RpcResult<()> {
        self.application
            .remove_workspace(&request.id)
            .map_err(rpc_error)
    }
}
