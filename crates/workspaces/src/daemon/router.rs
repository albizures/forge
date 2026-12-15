//! From requests to operations and back.
use super::{Shared, doctor, here, projects, recover, removal, root_links, workspaces, worktrees};
use crate::{
    build::Build,
    failure::{Failure, Word},
    wire::{
        COMMIT_HEADER, Operation, PROTOCOL_HEADER,
        status::{DaemonStatus, Status},
    },
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use forge_tool_contract::STATUS_PATH;
use std::sync::Arc;

pub(super) fn router(status: DaemonStatus, shared: Shared) -> Router {
    let routes = Router::new();
    let routes = add(routes, workspaces::add);
    let routes = add(routes, workspaces::list);
    let routes = add(routes, workspaces::r#move);
    let routes = add(routes, workspaces::remove);
    let routes = add(routes, projects::add);
    let routes = add(routes, projects::list);
    let routes = add(routes, projects::list_all);
    let routes = add(routes, projects::info);
    let routes = add(routes, projects::edit);
    let routes = add(routes, projects::r#move);
    let routes = add(routes, projects::remove);
    let routes = add(routes, here::here);
    let routes = add(routes, worktrees::create);
    let routes = add(routes, worktrees::info);
    let routes = add(routes, worktrees::list);
    let routes = add(routes, worktrees::hook_succeeded);
    let routes = add(routes, recover::recover);
    let routes = add(routes, removal::remove);
    let routes = add(routes, doctor::doctor);
    let routes = add(routes, root_links::check);
    let routes = add(routes, root_links::create);
    let build = status.build.clone();
    let contract = forge_tool_contract::Status {
        identity: build.identity(),
        // The clock gave a time since the epoch, which is never negative.
        started: status.started.unsigned_abs(),
    };
    // Without the store, so that they answer whatever the database does.
    let routes = routes.route(STATUS_PATH, get(move || async move { Json(contract) }));
    let routes = routes.route(
        Status::PATH,
        post(move |Json(Status {}): Json<Status>| async move { Json(status) }),
    );
    routes
        .with_state(Arc::new(shared))
        // Outside everything, including unknown paths and bodies that cannot be read.
        .layer(middleware::from_fn_with_state(
            Arc::new(build),
            check_protocol,
        ))
}

/// Serves an operation with a function that may block on the store or the filesystem.
fn add<O>(
    routes: Router<Arc<Shared>>,
    serve: fn(&Shared, &O) -> Result<O::Answer, Failure>,
) -> Router<Arc<Shared>>
where
    O: Operation + Send + 'static,
    O::Answer: Send + 'static,
{
    routes.route(
        O::PATH,
        post(
            move |State(shared): State<Arc<Shared>>, Json(request): Json<O>| async move {
                let served = tokio::task::spawn_blocking(move || serve(&shared, &request)).await;
                match served {
                    Ok(Ok(answer)) => Ok(Json(answer)),
                    Ok(Err(failure)) => {
                        // Not its message, which may repeat what the caller said.
                        tracing::info!(operation = O::PATH, result = failure.word.text());
                        Err(Refusal(failure))
                    }
                    Err(error) => {
                        tracing::error!(operation = O::PATH, %error, "a command did not finish");
                        Err(Refusal(Failure::new(
                            Word::Unknown,
                            "the daemon failed while doing this.",
                        )))
                    }
                }
            },
        ),
    )
}

/// A failure, as an answer.
struct Refusal(Failure);

impl IntoResponse for Refusal {
    fn into_response(self) -> Response {
        (StatusCode::UNPROCESSABLE_ENTITY, Json(self.0)).into_response()
    }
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
