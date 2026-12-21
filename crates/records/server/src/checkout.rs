use super::{Service, rpc_error};
use forge_records_rpc::{
    CheckoutApiServer, CheckoutChangedResponse, CheckoutClearRequest, CheckoutSetRequest,
};
use jsonrpsee::core::{RpcResult, async_trait};

/// The daemon never touches the filesystem for a Checkout.
#[async_trait]
impl CheckoutApiServer for Service {
    async fn set(&self, request: CheckoutSetRequest) -> RpcResult<CheckoutChangedResponse> {
        self.application
            .set_checkout(
                request.record,
                forge_records_app::checkout::Checkout {
                    machine: request.machine,
                    path: request.path,
                },
                request.replace,
            )
            .map(Into::into)
            .map_err(rpc_error)
    }

    async fn clear(&self, request: CheckoutClearRequest) -> RpcResult<CheckoutChangedResponse> {
        self.application
            .clear_checkout(request.record)
            .map(Into::into)
            .map_err(rpc_error)
    }
}
