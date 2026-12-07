//! Client-side routing: capture cwd here, never at the daemon.
use forge_records_rpc::{
    AddRecordCommentRequest, DeleteRecordCommentRequest, DoneRecordRequest, EditRecordRequest,
    ListRecordCommentsResponse, ListRecordUpdatesResponse, ListRecordsRequest, ListRecordsResponse,
    OpenGrillingUnderWayfinderRequest, OpenRecordRequest, OpenSpecRequest, OpenTaskRequest,
    OpenTaskUnderSpecRequest, OpenTaskUnderWayfinderRequest, OpenWayfinderRequest,
    ReadyRecordsRequest, ReadyRecordsResponse, RecordApiClient, RecordCommentResponse,
    RecordIdRequest, RecordResponse, RecordSelection, RelateRecordRequest, SelectedRecordRequest,
};
use jsonrpsee::http_client::HttpClient;

#[derive(Clone, Debug)]
pub struct RecordEndpoint {
    pub url: String,
    pub workspace: Option<String>,
}
impl From<&str> for RecordEndpoint {
    fn from(url: &str) -> Self {
        Self {
            url: url.into(),
            workspace: None,
        }
    }
}
impl From<&String> for RecordEndpoint {
    fn from(url: &String) -> Self {
        Self::from(url.as_str())
    }
}
impl From<(&str, Option<&str>)> for RecordEndpoint {
    fn from((url, workspace): (&str, Option<&str>)) -> Self {
        Self {
            url: url.into(),
            workspace: workspace.map(str::to_owned),
        }
    }
}

pub(super) struct RecordClient {
    client: HttpClient,
    selection: RecordSelection,
}
pub(super) fn record_client(endpoint: impl Into<RecordEndpoint>) -> Result<RecordClient, String> {
    let endpoint = endpoint.into();
    let cwd = std::env::current_dir().map_err(|error| error.to_string())?;
    Ok(RecordClient {
        client: super::client(&endpoint.url)?,
        selection: RecordSelection {
            workspace: endpoint.workspace,
            cwd: Some(cwd.to_string_lossy().into_owned()),
        },
    })
}
macro_rules! requests {
    ($($method:ident($request:ty) -> $response:ty;)+) => {
        impl RecordClient {
            $(pub(super) async fn $method(&self, record: $request) -> Result<$response, jsonrpsee::core::client::Error> {
                RecordApiClient::$method(&self.client, SelectedRecordRequest { selection: self.selection.clone(), record }).await
            })+
        }
    }
}
macro_rules! worktree_requests {
    ($($local:ident => $method:ident($request:ty) -> $response:ty;)+) => {
        impl RecordClient {
            $(pub(super) async fn $local(&self, record: $request) -> Result<$response, jsonrpsee::core::client::Error> {
                forge_records_rpc::WorktreeApiClient::$method(&self.client, SelectedRecordRequest { selection: self.selection.clone(), record }).await
            })+
        }
    }
}
worktree_requests! {
    worktree_setup_hook => setup_hook_set(forge_records_rpc::SetProjectSetupHookRequest) -> ();
    worktree_setup_hook_show => setup_hook_show(forge_records_rpc::ShowProjectSetupHookRequest) -> forge_records_rpc::ProjectSetupHookResponse;
    worktree_create => create(forge_records_rpc::CreateManagedWorktreeRequest) -> forge_records_rpc::ManagedWorktreeResponse;
    worktree_recover => recover(RecordIdRequest) -> forge_records_rpc::ManagedWorktreeResponse;
    worktree_info => info(RecordIdRequest) -> forge_records_rpc::ManagedWorktreeResponse;
    worktree_list => list(forge_records_rpc::ListManagedWorktreesRequest) -> forge_records_rpc::ListManagedWorktreesResponse;
    worktree_remove => remove(forge_records_rpc::RemoveManagedWorktreeRequest) -> ();
    worktree_doctor => doctor(forge_records_rpc::ListManagedWorktreesRequest) -> forge_records_rpc::WorktreeDoctorResponse;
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
