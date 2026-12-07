use super::{Service, rpc_error};
use forge_records_rpc::{
    CheckoutApiServer, CheckoutChangedResponse, CheckoutClearRequest, CheckoutSetRequest,
    SelectedRecordRequest,
};
use jsonrpsee::core::{RpcResult, async_trait};

/// The Task's id decides the Workspace; a set's `workspace` is only compared with it. The daemon
/// never touches the filesystem for a Checkout.
#[async_trait]
impl CheckoutApiServer for Service {
    async fn set(
        &self,
        request: SelectedRecordRequest<CheckoutSetRequest>,
    ) -> RpcResult<CheckoutChangedResponse> {
        let SelectedRecordRequest { workspace, record } = request;
        self.application
            .set_checkout(
                record.task,
                forge_records_app::checkout::Checkout {
                    machine: record.machine,
                    path: record.path,
                },
                &workspace,
                record.replace,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn clear(&self, request: CheckoutClearRequest) -> RpcResult<CheckoutChangedResponse> {
        self.application
            .clear_checkout(request.task)
            .map(Into::into)
            .map_err(rpc_error)
    }
}
