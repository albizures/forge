//! Client-side routing: capture cwd here, never at the daemon.
use crate::client::Client;
use forge_records_rpc::{
    AddRecordCommentRequest, DeleteRecordCommentRequest, DoneRecordRequest, EditRecordRequest,
    ListRecordCommentsResponse, ListRecordUpdatesResponse, ListRecordsRequest, ListRecordsResponse,
    OpenGrillingUnderWayfinderRequest, OpenRecordRequest, OpenSpecRequest, OpenTaskRequest,
    OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest, OpenWayfinderRequest,
    ReadyRecordsRequest, ReadyRecordsResponse, RecordApiClient, RecordCommentResponse,
    RecordIdRequest, RecordResponse, RecordSelection, RelateRecordRequest, SelectedRecordRequest,
};

/// Where Record calls go and how they are routed: the daemon's client, `--workspace` and the
/// client's canonical working directory.
#[derive(Clone, Debug)]
pub(crate) struct RecordEndpoint {
    pub(crate) client: Client,
    pub(crate) workspace: Option<String>,
    pub(crate) cwd: Option<String>,
}

pub(crate) struct RecordClient<'a> {
    client: &'a Client,
    selection: RecordSelection,
}
pub(crate) fn record_client(endpoint: &RecordEndpoint) -> RecordClient<'_> {
    RecordClient {
        client: &endpoint.client,
        selection: RecordSelection {
            workspace: endpoint.workspace.clone(),
            cwd: endpoint.cwd.clone(),
        },
    }
}
macro_rules! requests {
    ($($method:ident($request:ty) -> $response:ty;)+) => {
        impl RecordClient<'_> {
            $(pub(crate) async fn $method(&self, record: $request) -> Result<$response, jsonrpsee::core::client::Error> {
                RecordApiClient::$method(self.client, SelectedRecordRequest { selection: self.selection.clone(), record }).await
            })+
        }
    }
}
requests! {
    check_add(forge_records_rpc::CheckAddRequest) -> forge_records_rpc::Check;
    check_delete(forge_records_rpc::NoteIdRequest) -> forge_records_rpc::Check;
    check_list(forge_records_rpc::CheckListRequest) -> Vec<forge_records_rpc::Check>;
    finding_raise(forge_records_rpc::FindingRaiseRequest) -> forge_records_rpc::Finding;
    finding_resolve(forge_records_rpc::FindingChangeRequest) -> forge_records_rpc::Finding;
    finding_reopen(forge_records_rpc::FindingChangeRequest) -> forge_records_rpc::Finding;
    finding_list(forge_records_rpc::FindingListRequest) -> Vec<forge_records_rpc::Finding>;

    open_initiative(OpenRecordRequest) -> RecordResponse;
    ready(ReadyRecordsRequest) -> ReadyRecordsResponse;
    open(OpenRecordRequest) -> RecordResponse;
    open_spec(OpenSpecRequest) -> RecordResponse;
    open_task(OpenTaskRequest) -> RecordResponse;
    open_wayfinder(OpenWayfinderRequest) -> RecordResponse;
    open_task_under_spec(OpenTaskUnderSpecRequest) -> RecordResponse;
    open_task_under_wayfinder(OpenTaskUnderWayfinderRequest) -> RecordResponse;
    open_grilling_under_wayfinder(OpenGrillingUnderWayfinderRequest) -> RecordResponse;
    list(ListRecordsRequest) -> ListRecordsResponse;
    show(RecordIdRequest) -> RecordResponse;
    edit(EditRecordRequest) -> RecordResponse;
    start(RecordIdRequest) -> RecordResponse;
    done(DoneRecordRequest) -> RecordResponse;
    reopen(forge_records_rpc::ReopenRecordRequest) -> RecordResponse;
    relate(RelateRecordRequest) -> RecordResponse;
    unrelate(RelateRecordRequest) -> RecordResponse;
    comment(AddRecordCommentRequest) -> RecordCommentResponse;
    comments(RecordIdRequest) -> ListRecordCommentsResponse;
    updates(RecordIdRequest) -> ListRecordUpdatesResponse;
    comment_delete(DeleteRecordCommentRequest) -> ();
}
