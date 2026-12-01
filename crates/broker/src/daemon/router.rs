//! From requests to the store and back.
use crate::{
    build::Build,
    failure::{Failure, Word},
    store::Store,
    wire::{
        self, COMMIT_HEADER, Operation, PROTOCOL_HEADER,
        status::{DaemonStatus, Status},
    },
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::post,
};
use std::sync::Arc;

pub(super) fn router(store: Arc<Store>, status: DaemonStatus) -> Router {
    let routes = Router::new();
    let routes = add(routes, |store, request: &wire::register::Register| {
        store.register(request)
    });
    let routes = add(routes, |store, request: &wire::agents::Agents| {
        store.agents(request.name.as_deref(), request.retired)
    });
    let routes = add(routes, |store, request: &wire::send::Send| {
        store.send(request)
    });
    let routes = add(routes, |store, request: &wire::reply::Reply| {
        store.reply(request)
    });
    let routes = add(routes, |store, request: &wire::read::Read| {
        store.messages(request)
    });
    let routes = add(routes, |store, request: &wire::read::MarkRead| {
        store.mark_read(request)
    });
    let routes = add(routes, |store, request: &wire::inbox::Inbox| {
        store.inbox(request)
    });
    let build = status.build.clone();
    // Without the store, so that it answers whatever the database does.
    let routes = routes.route(
        Status::PATH,
        post(move |Json(Status {}): Json<Status>| async move { Json(status) }),
    );
    routes
        .with_state(store)
        // Outside everything, including unknown paths and bodies that cannot be read.
        .layer(middleware::from_fn_with_state(
            Arc::new(build),
            check_protocol,
        ))
}

/// Serves an operation with a function of the store, which may block on it.
fn add<O>(
    routes: Router<Arc<Store>>,
    serve: fn(&Store, &O) -> Result<O::Answer, Failure>,
) -> Router<Arc<Store>>
where
    O: Operation + Send + 'static,
    O::Answer: Send + 'static,
{
    routes.route(
        O::PATH,
        post(
            move |State(store): State<Arc<Store>>, Json(request): Json<O>| async move {
                let check = request.check_if_lost();
                let served = tokio::task::spawn_blocking(move || serve(&store, &request)).await;
                match served {
                    Ok(Ok(answer)) => Ok(Json(answer)),
                    Ok(Err(failure)) => {
                        // Not its message, which may repeat what the caller said.
                        tracing::info!(operation = O::PATH, result = failure.word.text());
                        Err(Refusal(failure))
                    }
                    Err(error) => {
                        tracing::error!(operation = O::PATH, %error, "a command did not finish");
                        Err(Refusal(unfinished(check)))
                    }
                }
            },
        ),
    )
}

fn unfinished(check: Option<String>) -> Failure {
    let message = "the daemon failed while doing this.";
    match check {
        Some(check) => Failure::new(Word::Unknown, message).next(check),
        None => Failure::new(Word::BrokerUnavailable, message),
    }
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
async fn check_protocol(State(build): State<Arc<Build>>, request: Request, next: Next) -> Response {
    let mut response = if speaks(request.headers(), build.protocol) {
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
