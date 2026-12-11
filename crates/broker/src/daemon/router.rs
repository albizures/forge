//! From requests to the store and back.
use super::{
    Shared, UNFINISHED, spawning,
    tokens::{self, Bearer},
    waiting::Waiting,
};
use crate::{
    blocks,
    build::Build,
    clock,
    failure::{Failure, Word},
    issuers,
    name::Name,
    store::{Accepted, Found, Whom},
    wire::{
        self, COMMIT_HEADER, Operation, PROTOCOL_HEADER,
        block::{BlockAdd, BlockList, BlockRemove},
        register::Running,
        retire::Retire,
        sighting::Sighting,
        spawn::Spawn,
        status::{DaemonStatus, Status},
        trust::{TrustAdd, TrustList, TrustRemove},
        wait::Wait,
    },
};
use axum::{
    Extension, Json, Router,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, Method, StatusCode},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use forge_tool_contract::STATUS_PATH;
use std::sync::Arc;
use tokio::task::JoinError;

pub(super) fn router(status: DaemonStatus, waiting: Waiting) -> Router {
    let routes = Router::new();
    let routes = add_as(
        routes,
        |shared, request: &wire::register::Register, bearer| {
            let session = tokens::session(bearer, request.session.as_ref())?;
            let Accepted {
                mut registered,
                past,
            } = shared.store.register(request, &session)?;
            let looks = shared.check(&Whom::Acting(&session, past));
            let look = looks.iter().find(|look| Some(look.sought.row) == past);
            if let Some(previous) = registered.change.previous_mut()
                && let Some(look) = look
            {
                let running = match look.found {
                    Found::Present(_) => Running::Shown,
                    Found::Absent if look.sought.sighted => Running::NotFound,
                    Found::Absent => Running::Unknown,
                };
                // Told only if a second attempt is told it too. What goes wrong is logged.
                if shared.store.appears(&request.id, running).is_ok() {
                    previous.running = running;
                }
            }
            Ok(registered)
        },
    );
    let routes = add_as(routes, |shared, request: &wire::agents::Agents, _| {
        let (name, since) = (request.name.as_deref(), clock::now()?);
        shared.check(&Whom::Listed(name));
        shared
            .store
            .agents(name, request.retired, since, &shared.waits)
    });
    let routes = add_as(routes, |shared, request: &wire::send::Send, bearer| {
        let session = tokens::session(bearer, request.session.as_ref())?;
        let mut sent = shared.store.send(request, &session, &shared.waits)?;
        shared.check(&Whom::SentTo(&request.id));
        sent.sighting = known(shared, &request.id);
        Ok(sent)
    });
    let routes = add_as(routes, |shared, request: &wire::reply::Reply, bearer| {
        let session = tokens::session(bearer, request.session.as_ref())?;
        let mut replied = shared.store.reply(request, &session, &shared.waits)?;
        replied.sighting = known(shared, &request.id);
        Ok(replied)
    });
    let routes = add_as(routes, |shared, request: &wire::read::Read, bearer| {
        let reader = tokens::reader(bearer, request.reader.as_ref())?;
        shared.store.messages(&request.what, &reader)
    });
    let routes = add_as(routes, |shared, request: &wire::read::MarkRead, bearer| {
        let session = tokens::session(bearer, request.session.as_ref())?;
        shared.store.mark_read(request, &session)
    });
    let routes = add_as(routes, |shared, request: &wire::inbox::Inbox, bearer| {
        let session = tokens::session(bearer, request.session.as_ref())?;
        shared.check(&Whom::AwaitedBy(&session));
        shared.store.inbox(&session)
    });
    let routes = add(routes, |shared, request: &wire::spawn::Instructions| {
        shared.store.instructions(request)
    });
    let routes = trust(routes);
    let routes = retire(routes);
    let routes = block(routes);
    let routes = routes.route(
        Spawn::PATH,
        post(
            |State(shared): State<Arc<Shared>>, Json(request): Json<Spawn>| async move {
                let check = request.check_if_lost();
                // By itself, so that it goes on if its caller goes.
                let spawning = tokio::spawn(spawning::spawn(shared, Arc::new(request)));
                answer::<Spawn>(spawning.await, check)
            },
        )
        .route_layer(middleware::from_fn(tokens::not_for_token_holders)),
    );
    let shared = Arc::clone(&waiting.shared);
    let routes = routes.route(
        Wait::PATH,
        post(
            move |bearer: Option<Extension<Bearer>>, Json(request): Json<Wait>| async move {
                let bearer = bearer.map(|Extension(bearer)| bearer);
                match tokens::session(bearer.as_ref(), request.session.as_ref()) {
                    Ok(session) => waiting.answer(request, session),
                    Err(failure) => Refusal(failure).into_response(),
                }
            },
        ),
    );
    let build = &status.build;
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
    routes.with_state(shared)
}

/// Refuses a client of another protocol, outside everything else, including unknown paths, bodies
/// that cannot be read and the token layer.
pub(super) fn checked(routes: Router, build: Arc<Build>) -> Router {
    routes.layer(middleware::from_fn_with_state(build, check_protocol))
}

/// The Operator's commands on the Issuers broker trusts.
fn trust(routes: Router<Arc<Shared>>) -> Router<Arc<Shared>> {
    let routes = add(routes, |shared, request: &TrustAdd| {
        let key = issuers::key(&request.key)?;
        let nickname = request.nickname.as_deref().map(issuers::nickname);
        let added = shared
            .store
            .trust(&key, nickname.transpose()?, clock::now()?)?;
        tracing::info!(kid = added.key_id, "trusted an Issuer");
        Ok(added)
    });
    let routes = add(routes, |shared, request: &TrustRemove| {
        let removed = shared
            .store
            .distrust(&issuers::stored_form(&request.issuer), shared.restricted)?;
        tracing::info!(kid = removed.key_id, "no longer trusts an Issuer");
        Ok(removed)
    });
    add(routes, |shared, TrustList {}: &TrustList| {
        shared.store.issuers()
    })
}

/// The Operator's command that Retires the Agent holding a Name.
fn retire(routes: Router<Arc<Shared>>) -> Router<Arc<Shared>> {
    add(routes, |shared, request: &Retire| {
        let name = Name::parse(&request.name)?;
        let retired = shared.store.retire(&name, clock::now()?)?;
        tracing::info!(name = retired.name, "Retired an Agent");
        Ok(retired)
    })
}

/// The Operator's commands on the Principals whose tokens broker refuses.
fn block(routes: Router<Arc<Shared>>) -> Router<Arc<Shared>> {
    let routes = add(routes, |shared, request: &BlockAdd| {
        let principal = blocks::principal(&request.principal)?;
        let added = shared.store.block(&principal, clock::now()?)?;
        tracing::info!(principal = %principal, "blocked a Principal");
        Ok(added)
    });
    let routes = add(routes, |shared, request: &BlockRemove| {
        let principal = blocks::principal(&request.principal)?;
        let removed = shared.store.unblock(&principal)?;
        tracing::info!(principal = %principal, "no longer blocks a Principal");
        Ok(removed)
    });
    add(routes, |shared, BlockList {}: &BlockList| {
        shared.store.blocked()
    })
}

/// What is known of the Recipient of a Message that is stored, whatever becomes of this.
fn known(shared: &Shared, message: &str) -> Sighting {
    let known = shared.store.recipient_sighting(message);
    known.unwrap_or(Sighting::Unknown)
}

/// What serves an operation for a caller who may have given a token.
type ServeAs<O> = fn(&Shared, &O, Option<&Bearer>) -> Result<<O as Operation>::Answer, Failure>;

/// Serves an operation that a token holder may ask for, with the Principal of its token if it
/// gave one.
fn add_as<O>(routes: Router<Arc<Shared>>, serve: ServeAs<O>) -> Router<Arc<Shared>>
where
    O: Operation + Send + 'static,
    O::Answer: Send + 'static,
{
    routes.route(
        O::PATH,
        post(
            move |State(shared): State<Arc<Shared>>,
                  bearer: Option<Extension<Bearer>>,
                  Json(request): Json<O>| async move {
                let check = request.check_if_lost();
                let bearer = bearer.map(|Extension(bearer)| bearer);
                let served =
                    tokio::task::spawn_blocking(move || serve(&shared, &request, bearer.as_ref()))
                        .await;
                answer::<O>(served, check)
            },
        ),
    )
}

/// Serves an operation with a function that may block on the store, to anyone but a token holder.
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
                let check = request.check_if_lost();
                let served = tokio::task::spawn_blocking(move || serve(&shared, &request)).await;
                answer::<O>(served, check)
            },
        )
        .route_layer(middleware::from_fn(tokens::not_for_token_holders)),
    )
}

fn answer<O: Operation>(
    served: Result<Result<O::Answer, Failure>, JoinError>,
    check: Option<String>,
) -> Result<Json<O::Answer>, Refusal> {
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
}

fn unfinished(check: Option<String>) -> Failure {
    match check {
        Some(check) => Failure::new(Word::Unknown, UNFINISHED).next(check),
        None => Failure::new(Word::BrokerUnavailable, UNFINISHED),
    }
}

/// A failure, as an answer.
pub(super) struct Refusal(pub(super) Failure);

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
