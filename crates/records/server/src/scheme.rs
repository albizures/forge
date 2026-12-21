use super::{Service, rpc_error};
use forge_records_rpc::{
    SchemeApiServer, SchemeListResponse, SchemeShowRequest, SchemeShowResponse, SchemeTextRequest,
    SchemeVersionResponse,
};
use jsonrpsee::core::{RpcResult, async_trait};

#[async_trait]
impl SchemeApiServer for Service {
    async fn register(&self, request: SchemeTextRequest) -> RpcResult<SchemeVersionResponse> {
        self.application
            .register_scheme(&request.text)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn check(&self, request: SchemeTextRequest) -> RpcResult<SchemeVersionResponse> {
        self.application
            .check_scheme(&request.text)
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn list(&self) -> RpcResult<SchemeListResponse> {
        self.application
            .scheme_versions()
            .map(|versions| SchemeListResponse {
                versions: versions.into_iter().map(Into::into).collect(),
            })
            .map_err(rpc_error)
    }

    async fn show(&self, request: SchemeShowRequest) -> RpcResult<SchemeShowResponse> {
        self.application
            .scheme_version(&request.name, request.version)
            .map(Into::into)
            .map_err(rpc_error)
    }
}
