//! The token layer that both sockets serve through. It reads `Authorization: Bearer`, checks the
//! Identity Token against the trusted Issuers, refuses Blocked and Retired Principals, and hands
//! the handlers the Principal. A token is never logged or stored.
use super::{Shared, router::Refusal};
use crate::{
    clock,
    failure::{Failure, Word},
    identity::{Reader, Session},
    store::Standing,
    wire::{
        Operation,
        agents::Agents,
        inbox::Inbox,
        read::{MarkRead, Read},
        register::Register,
        reply::Reply,
        send::Send,
        status::Status,
        wait::Wait,
    },
};
use axum::{
    Router,
    extract::{Request, State},
    http::{Method, header::AUTHORIZATION},
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use forge_identity::Principal;
use forge_tool_contract::STATUS_PATH;
use std::{sync::Arc, time::SystemTime};

/// Whether a socket's requests must carry a token.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) enum Rule {
    /// `broker.sock`: a token is optional, and host Sessions name themselves.
    Optional,
    /// The Restricted Socket: identity comes only from a token.
    Required,
}

/// The Principal of a token that was accepted, for the handlers.
#[derive(Clone, Debug)]
pub(crate) struct Bearer(pub(crate) Principal);

/// What a token holder may ask for. Everything else is refused to it, on either socket.
const TOKEN_HOLDERS_MAY: &[&str] = &[
    Register::PATH,
    Status::PATH,
    Send::PATH,
    Inbox::PATH,
    Read::PATH,
    MarkRead::PATH,
    Reply::PATH,
    Wait::PATH,
    Agents::PATH,
];

#[derive(Clone)]
struct Gate {
    shared: Arc<Shared>,
    rule: Rule,
}

/// Puts the token layer around a socket's routes.
pub(super) fn layer(routes: Router, shared: Arc<Shared>, rule: Rule) -> Router {
    routes.layer(middleware::from_fn_with_state(Gate { shared, rule }, check))
}

async fn check(State(gate): State<Gate>, mut request: Request, next: Next) -> Response {
    // The Tool Contract's status query, for health checks and the client's retries.
    if request.method() == Method::GET && request.uri().path() == STATUS_PATH {
        return next.run(request).await;
    }
    let header = request.headers().get(AUTHORIZATION).cloned();
    let Some(header) = header else {
        return match gate.rule {
            Rule::Optional => next.run(request).await,
            Rule::Required => {
                tracing::info!("refused a request without an Identity Token");
                refuse(
                    Failure::new(
                        Word::NoIdentity,
                        "no Identity Token was sent, and the Restricted Socket serves only requests that carry one.",
                    )
                    .next("tell your user. Agents on the Restricted Socket need FORGE_IDENTITY set."),
                )
            }
        };
    };
    let token = header
        .to_str()
        .ok()
        .and_then(|value| value.strip_prefix("Bearer "))
        .map(str::trim)
        .unwrap_or_default()
        .to_owned();
    let principal = match accept(&gate.shared, token).await {
        Ok(principal) => principal,
        Err(failure) => return refuse(failure),
    };
    if !TOKEN_HOLDERS_MAY.contains(&request.uri().path()) {
        tracing::info!(principal = %principal, path = request.uri().path(), "refused a token holder");
        return refuse(Failure::refused(
            "this is not for a token holder, who may register, send, read, reply, wait and list Agents only.",
        ));
    }
    request.extensions_mut().insert(Bearer(principal));
    next.run(request).await
}

/// Checks a token, and its Principal's standing.
async fn accept(shared: &Arc<Shared>, token: String) -> Result<Principal, Failure> {
    shared
        .on_store(move |store| {
            let trusted = store.trusted_keys()?;
            let checked = match forge_identity::check(&token, &trusted, SystemTime::now()) {
                Ok(checked) => checked,
                Err(refusal) => {
                    let kid = forge_identity::untrusted_key_id(&token);
                    tracing::warn!(reason = %refusal, kid, "refused an Identity Token");
                    return Err(token_refused(&refusal.to_string()));
                }
            };
            let (principal, kid) = (checked.principal, checked.key_id.to_string());
            match store.standing(&principal)? {
                Standing::Blocked => {
                    tracing::warn!(reason = "Blocked", kid, principal = %principal, "refused an Identity Token");
                    Err(token_refused("its Principal is Blocked"))
                }
                Standing::Retired { name, at } => {
                    tracing::warn!(reason = "Retired", kid, principal = %principal, "refused an Identity Token");
                    Err(Failure::new(
                        Word::AgentRetired,
                        format!("{name} was Retired at {}.", clock::local(at)),
                    )
                    .next("stop using the broker and tell your user."))
                }
                Standing::Usable => {
                    store.token_seen(&principal, clock::now()?)?;
                    Ok(principal)
                }
            }
        })
        .await
}

/// The Session a request acts through: the one of its token's holder, or the one its body names.
/// Identity has one source, so a request with both is refused.
pub(super) fn session(
    bearer: Option<&Bearer>,
    named: Option<&Session>,
) -> Result<Session, Failure> {
    match (bearer, named) {
        (Some(_), Some(_)) => Err(Failure::refused(
            "this request carries both an Identity Token and a Session; with a token, identity comes from the token alone.",
        )),
        (Some(Bearer(principal)), None) => Ok(Session::of_token(principal)),
        (None, Some(session)) => Ok(session.clone()),
        (None, None) => Err(Failure::new(
            Word::NoIdentity,
            "this request names no Session and carries no Identity Token.",
        )),
    }
}

/// Who reads: the token's holder, or whom the body names. A token holder is never the Operator.
pub(super) fn reader(bearer: Option<&Bearer>, named: Option<&Reader>) -> Result<Reader, Failure> {
    match (bearer, named) {
        (Some(_), Some(Reader::Operator)) => Err(Failure::refused(
            "--operator is not for a token holder, who reads only as its own Agent.",
        )),
        (_, Some(Reader::Session(named))) => session(bearer, Some(named)).map(Reader::Session),
        (_, Some(Reader::Operator)) => Ok(Reader::Operator),
        (_, None) => session(bearer, None).map(Reader::Session),
    }
}

fn token_refused(because: &str) -> Failure {
    Failure::new(
        Word::TokenRefused,
        format!("the Identity Token was refused: {because}."),
    )
    .next("tell your user. Do not register again.")
}

fn refuse(failure: Failure) -> Response {
    Refusal(failure).into_response()
}
