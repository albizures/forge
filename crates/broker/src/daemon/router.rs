//! From requests to the store and back.
use super::{
    Shared, UNFINISHED,
    tokens::{self, Bearer},
    waiting::Waiting,
};
use crate::{
    blocks,
    build::Build,
    clock,
    failure::{Failure, Word},
    identity::Reader,
    issuers, listeners,
    name::Name,
    wire::{
        self, COMMIT_HEADER, Operation, PROTOCOL_HEADER,
        block::{BlockAdd, BlockList, BlockRemove},
        notices::{Listen, MarkNoticed, Notices, StopListening},
        retire::Retire,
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
            let accepted = shared.store.register(request, &session)?;
            Ok(accepted.registered)
        },
    );
    let routes = add_as(
        routes,
        |shared, request: &wire::participants::Participants, _| {
            shared.store.participants(
                request.name.as_deref(),
                request.retired,
                &shared.attending(),
            )
        },
    );
    let routes = add_as(routes, |shared, request: &wire::send::Send, bearer| {
        let session = tokens::session(bearer, request.told.session.as_ref())?;
        let asking = tokens::asking(bearer, &session, request.told.beside_token.as_ref())?;
        let answer = shared.store.send(request, &session, &shared.attending())?;
        Ok(shared.hinted(asking.as_ref(), answer))
    });
    let routes = add_as(routes, |shared, request: &wire::reply::Reply, bearer| {
        let session = tokens::session(bearer, request.session.as_ref())?;
        shared.store.reply(request, &session, &shared.attending())
    });
    let routes = add_as(routes, |shared, request: &wire::read::Read, bearer| {
        let reader = tokens::reader(bearer, request.reader.as_ref())?;
        let asking = match &reader {
            Reader::Session(session) => {
                tokens::asking(bearer, session, request.beside_token.as_ref())?
            }
            Reader::Operator => None,
        };
        let answer = shared.store.messages(&request.what, &reader)?;
        Ok(shared.hinted(asking.as_ref(), answer))
    });
    let routes = add_as(routes, |shared, request: &wire::read::MarkRead, bearer| {
        let session = tokens::session(bearer, request.session.as_ref())?;
        shared.store.mark_read(request, &session)
    });
    let routes = add_as(routes, |shared, request: &wire::inbox::Inbox, bearer| {
        let session = tokens::session(bearer, request.told.session.as_ref())?;
        let asking = tokens::asking(bearer, &session, request.told.beside_token.as_ref())?;
        let answer = shared.store.inbox(&session)?;
        Ok(shared.hinted(asking.as_ref(), answer))
    });
    let routes = notices(routes);
    let routes = trust(routes);
    let routes = retire(routes);
    let routes = block(routes);
    let shared = Arc::clone(&waiting.shared);
    let listening = waiting.clone();
    let routes = routes.route(
        Listen::PATH,
        post(
            move |bearer: Option<Extension<Bearer>>,
                  headers: HeaderMap,
                  Json(request): Json<Listen>| async move {
                let bearer = bearer.map(|Extension(bearer)| bearer);
                match tokens::told(bearer.as_ref(), &request.told) {
                    Ok((acting, told)) => {
                        listening.listen(request, acting, told, tokens::sent(&headers))
                    }
                    Err(failure) => Refusal(failure).into_response(),
                }
            },
        ),
    );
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

/// What a harness adapter asks for, except listening.
fn notices(routes: Router<Arc<Shared>>) -> Router<Arc<Shared>> {
    let routes = add_as(routes, |shared, request: &StopListening, bearer| {
        let (acting, told) = tokens::told(bearer, &request.told)?;
        let caller = listeners::Caller::new(&acting, &told);
        shared.listeners.stop(caller, request.begun, clock::now()?);
        Ok(())
    });
    let routes = add_as(routes, |shared, request: &MarkNoticed, bearer| {
        let (acting, told) = tokens::told(bearer, &request.told)?;
        shared.store.mark_noticed(request, &acting, &told)
    });
    routes.route(
        Notices::PATH,
        post(
            |State(shared): State<Arc<Shared>>,
             bearer: Option<Extension<Bearer>>,
             Json(request): Json<Notices>| async move {
                let bearer = bearer.map(|Extension(bearer)| bearer);
                let due = match tokens::told(bearer.as_ref(), &request.told) {
                    Ok((acting, told)) => shared.notices(request, acting, told).await,
                    Err(failure) => Err(failure),
                };
                answer::<Notices>(Ok(due), None)
            },
        ),
    )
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

/// The Operator's command that Retires the Participant holding a Name.
fn retire(routes: Router<Arc<Shared>>) -> Router<Arc<Shared>> {
    add(routes, |shared, request: &Retire| {
        let name = Name::parse(&request.name)?;
        let retired = shared.store.retire(&name, clock::now()?)?;
        tracing::info!(name = retired.name, "Retired a Participant");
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
