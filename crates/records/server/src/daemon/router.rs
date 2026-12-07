//! The socket's HTTP routes: the Tool Contract's status query, and the typed JSON-RPC contract
//! behind records' own protocol revision.
use crate::Service;
use axum::{
    Json, Router,
    extract::{DefaultBodyLimit, Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode, header::CONTENT_TYPE},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use forge_records_rpc::{
    Build, COMMIT_HEADER, CheckoutApiServer, DaemonApiServer, PROTOCOL_HEADER, ProjectApiServer,
    RPC_PATH, RecordApiServer, WorkspaceApiServer,
};
use forge_tool_contract::STATUS_PATH;
use jsonrpsee::RpcModule;
use std::sync::Arc;

/// The largest request body, as jsonrpsee's own HTTP server allows: a Record body can be long.
const BODY_LIMIT: usize = 10 * 1024 * 1024;

/// The JSON-RPC answer to a body that is no request.
const PARSE_ERROR: &str =
    r#"{"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}}"#;

/// Every typed method of the contract, from the one `#[rpc]` trait per namespace.
pub(super) fn methods(service: &Service) -> RpcModule<()> {
    let mut methods = RpcModule::new(());
    for module in [
        DaemonApiServer::into_rpc(service.clone()).remove_context(),
        WorkspaceApiServer::into_rpc(service.clone()).remove_context(),
        ProjectApiServer::into_rpc(service.clone()).remove_context(),
        RecordApiServer::into_rpc(service.clone()).remove_context(),
        CheckoutApiServer::into_rpc(service.clone()).remove_context(),
    ] {
        // The namespaces differ, so no two traits share a method name.
        methods
            .merge(module)
            .expect("each namespace's methods are its own");
    }
    methods
}

pub(super) fn router(build: Build, started: u64, methods: RpcModule<()>) -> Router {
    let contract = forge_tool_contract::Status {
        identity: build.identity(),
        started,
    };
    Router::new()
        // Without the store, so that it answers whatever the database does.
        .route(STATUS_PATH, get(move || async move { Json(contract) }))
        .route(RPC_PATH, post(rpc).with_state(Arc::new(methods)))
        .layer(DefaultBodyLimit::max(BODY_LIMIT))
        // Outside everything, including unknown paths and bodies that cannot be read.
        .layer(middleware::from_fn_with_state(
            Arc::new(build),
            check_protocol,
        ))
}

/// Answers one JSON-RPC call with the typed methods.
async fn rpc(State(methods): State<Arc<RpcModule<()>>>, body: String) -> Response {
    let answer = match methods.raw_json_request(&body, 1).await {
        Ok((answer, _)) => answer.get().to_owned(),
        Err(_) => PARSE_ERROR.to_owned(),
    };
    ([(CONTENT_TYPE, "application/json")], answer).into_response()
}

/// Refuses a client that speaks another protocol before looking at what it asks. Each answer says
/// which daemon this is, so the client can tell who must act.
///
/// The Tool Contract's status query is let through without the header: it is the same request on
/// every Tool.
async fn check_protocol(State(build): State<Arc<Build>>, request: Request, next: Next) -> Response {
    let contract = request.method() == Method::GET && request.uri().path() == STATUS_PATH;
    let mut response = if contract || speaks(request.headers(), build.protocol) {
        next.run(request).await
    } else {
        tracing::warn!("refused a client of another protocol");
        StatusCode::UPGRADE_REQUIRED.into_response()
    };
    let headers = response.headers_mut();
    headers.insert(PROTOCOL_HEADER, HeaderValue::from(build.protocol));
    if let Ok(commit) = HeaderValue::from_str(&build.commit) {
        headers.insert(COMMIT_HEADER, commit);
    }
    response
}

fn speaks(headers: &HeaderMap, protocol: u32) -> bool {
    headers
        .get(PROTOCOL_HEADER)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse().ok())
        == Some(protocol)
}
