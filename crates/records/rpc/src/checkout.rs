use crate::SelectedRecordRequest;
use forge_records_app::checkout::{Checkout, CheckoutChanged};
use jsonrpsee::{core::RpcResult, proc_macros::rpc};
use serde::{Deserialize, Serialize};

/// A Task's Checkout as it crosses the wire: a Machine and a canonical path, both opaque.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckoutResponse {
    pub machine: String,
    pub path: String,
}
impl From<Checkout> for CheckoutResponse {
    fn from(checkout: Checkout) -> Self {
        Self {
            machine: checkout.machine,
            path: checkout.path,
        }
    }
}
impl From<CheckoutResponse> for Checkout {
    fn from(checkout: CheckoutResponse) -> Self {
        Self {
            machine: checkout.machine,
            path: checkout.path,
        }
    }
}

/// A Checkout Update Log entry: the old and new values, either `null`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckoutUpdateResponse {
    pub from: Option<CheckoutResponse>,
    pub to: Option<CheckoutResponse>,
}

/// Sets a Task's Checkout. Sent in the [`SelectedRecordRequest`] envelope, whose `workspace` is
/// the Workspace Id of the Workspace Marker the CLI found above `path`: the daemon finds the
/// Task's Workspace from its id and refuses a different one. It never looks at `path`.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckoutSetRequest {
    pub task: u64,
    pub machine: String,
    pub path: String,
    #[serde(default)]
    pub replace: bool,
}

/// Clears a Task's Checkout. It names no Workspace: the Task decides it.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckoutClearRequest {
    pub task: u64,
}

/// The Task's Checkout after a set or clear, and whether it changed.
#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CheckoutChangedResponse {
    pub task: u64,
    pub workspace: String,
    pub checkout: Option<CheckoutResponse>,
    pub changed: bool,
}
impl From<CheckoutChanged> for CheckoutChangedResponse {
    fn from(changed: CheckoutChanged) -> Self {
        Self {
            task: changed.record.id,
            workspace: changed.record.workspace_id,
            checkout: changed.record.checkout.map(Into::into),
            changed: changed.changed,
        }
    }
}

/// A Task's Checkout. Neither call is confined to a selected Workspace.
#[rpc(client, server, namespace = "checkout")]
pub trait CheckoutApi {
    #[method(name = "set")]
    async fn set(
        &self,
        request: SelectedRecordRequest<CheckoutSetRequest>,
    ) -> RpcResult<CheckoutChangedResponse>;
    #[method(name = "clear")]
    async fn clear(&self, request: CheckoutClearRequest) -> RpcResult<CheckoutChangedResponse>;
}
