//! Calls that open Records by scope or list them, in the Workspace the CLI chose. The request
//! carries its id and nothing else about where the caller is. Calls that name a Record by id
//! choose no Workspace and go to the client directly.
use crate::client::Client;
use forge_records_rpc::{
    ListRecordsRequest, ListRecordsResponse, OpenRecordRequest, OpenSpecRequest, OpenTaskRequest,
    OpenWayfinderRequest, ReadyRecordsRequest, ReadyRecordsResponse, RecordApiClient,
    RecordResponse, WorkspaceRequest,
};

/// Where calls go: the daemon's client and the chosen Workspace.
#[derive(Clone, Debug)]
pub(crate) struct RecordEndpoint {
    pub(crate) client: Client,
    pub(crate) workspace: String,
}

impl RecordEndpoint {
    /// `record` in the chosen Workspace.
    pub(crate) fn selected<T>(&self, record: T) -> WorkspaceRequest<T> {
        WorkspaceRequest::new(self.workspace.clone(), record)
    }
}

pub(crate) struct RecordClient<'a> {
    endpoint: &'a RecordEndpoint,
}
pub(crate) fn record_client(endpoint: &RecordEndpoint) -> RecordClient<'_> {
    RecordClient { endpoint }
}
macro_rules! requests {
    ($($method:ident($request:ty) -> $response:ty;)+) => {
        impl RecordClient<'_> {
            $(pub(crate) async fn $method(&self, record: $request) -> Result<$response, jsonrpsee::core::client::Error> {
                RecordApiClient::$method(&self.endpoint.client, self.endpoint.selected(record)).await
            })+
        }
    }
}
requests! {
    open_initiative(OpenRecordRequest) -> RecordResponse;
    ready(ReadyRecordsRequest) -> ReadyRecordsResponse;
    open(OpenRecordRequest) -> RecordResponse;
    open_spec(OpenSpecRequest) -> RecordResponse;
    open_task(OpenTaskRequest) -> RecordResponse;
    open_wayfinder(OpenWayfinderRequest) -> RecordResponse;
    list(ListRecordsRequest) -> ListRecordsResponse;
}
