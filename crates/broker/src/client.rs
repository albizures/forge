//! The CLI's side of the socket.
mod events;
mod listening;
mod waiting;

pub(crate) use listening::Listening;

use crate::{
    build::{self, Build},
    failure::{Failure, Word},
    identity,
    limits::Limits,
    paths::{self, Env},
    wire::{COMMIT_HEADER, Operation, PROTOCOL_HEADER},
};
use http_body_util::{BodyExt, Full};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    client::conn::http1::SendRequest,
    header::{AUTHORIZATION, HeaderMap},
};
use hyper_util::rt::TokioIo;
use std::{io::ErrorKind, path::PathBuf, time::Duration};
use tokio::{net::UnixStream, runtime::Runtime, task::JoinHandle, time::Instant};

/// Pause between attempts to reach a daemon.
const RETRY: Duration = Duration::from_millis(50);

pub(crate) struct Client {
    socket: PathBuf,
    /// The Identity Token sent with every request, from `FORGE_IDENTITY`.
    token: Option<String>,
    shown_socket: String,
    limits: Limits,
    build: Build,
}

/// How one attempt went wrong.
enum Attempt {
    /// The daemon never had the request, for a reason other than that it does not run.
    NotSent(Option<String>),
    /// The daemon may have acted on the request, but its answer did not arrive.
    Lost,
    /// The same, and it was waited for as long as any is.
    Silent,
    /// Something answered that cannot be a broker.
    Foreign,
    /// It speaks an older protocol, so that one of this build's may yet take its place.
    Older(Failure),
    /// Definite, and not worth another attempt.
    Definite(Failure),
}

/// A connection for one request.
struct Connection {
    sender: SendRequest<Full<Bytes>>,
    request: Request<Full<Bytes>>,
    task: JoinHandle<hyper::Result<()>>,
}

impl Connection {
    async fn response(&mut self) -> hyper::Result<Response<Incoming>> {
        self.sender.send_request(self.request.clone()).await
    }
}

impl Drop for Connection {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Client {
    pub(crate) fn new(env: &Env, limits: Limits, build: &Build) -> Result<Self, Failure> {
        let socket = paths::client_socket(env).ok_or_else(|| unavailable(paths::NO_DIRECTORY))?;
        Ok(Self {
            shown_socket: paths::shown(&socket, env),
            socket,
            token: identity::token(env),
            limits,
            build: build.clone(),
        })
    }

    /// Sends a request, retrying while no daemon answers. An operation that changes something
    /// must be safe to send again.
    pub(crate) fn call<O: Operation>(&self, operation: &O) -> Result<O::Answer, Failure> {
        runtime()?.block_on(self.call_until_answered(operation))
    }

    /// Why nothing accepts a connection, if it is that no daemon runs.
    pub(crate) fn why_unreachable(&self) -> Option<&'static str> {
        let error = std::os::unix::net::UnixStream::connect(&self.socket).err()?;
        match error.kind() {
            ErrorKind::NotFound => Some("There is no such socket, so no daemon runs there."),
            ErrorKind::ConnectionRefused => {
                Some("The daemon that made this socket no longer runs.")
            }
            // A failure says this itself.
            _ => None,
        }
    }

    async fn call_until_answered<O: Operation>(&self, operation: &O) -> Result<O::Answer, Failure> {
        let body = serde_json::to_vec(operation)
            .map(Bytes::from)
            .map_err(|error| unavailable(&error.to_string()))?;
        let mut waited = self.limits.unavailable;
        let deadline = Instant::now() + waited;
        let mut lost = false;
        let failure = loop {
            let reason = match self.attempt::<O>(body.clone()).await {
                Ok(Err(failure)) if lost && failure.word.is_of_one_attempt() => break failure,
                Ok(result) => return result,
                Err(Attempt::Definite(failure) | Attempt::Older(failure)) => break failure,
                Err(Attempt::Foreign) => {
                    lost = true;
                    break unavailable("what answered is not a broker daemon.");
                }
                Err(Attempt::NotSent(reason)) => reason,
                Err(Attempt::Lost) => {
                    lost = true;
                    None
                }
                Err(Attempt::Silent) => {
                    lost = true;
                    waited = waited.max(self.limits.answer);
                    None
                }
            };
            let now = Instant::now();
            if now >= deadline {
                break self.no_answer(waited, reason);
            }
            tokio::time::sleep(RETRY.min(deadline - now)).await;
        };
        match operation.check_if_lost() {
            Some(check) if lost => Err(Failure::new(
                Word::Unknown,
                format!(
                    "the answer to this {} was lost; it may have been done.",
                    O::PATH.trim_start_matches('/')
                ),
            )
            .next(check)),
            _ => Err(failure),
        }
    }

    async fn attempt<O: Operation>(
        &self,
        body: Bytes,
    ) -> Result<Result<O::Answer, Failure>, Attempt> {
        let mut connection = self.connect(O::PATH, body).await?;
        let answer = tokio::time::timeout(self.limits.answer, async {
            let (parts, body) = connection.response().await?.into_parts();
            let body = body.collect().await?.to_bytes();
            Ok::<_, hyper::Error>(Response::from_parts(parts, body))
        })
        .await;
        let response = answer
            .map_err(|_| Attempt::Silent)?
            .map_err(|_| Attempt::Lost)?;
        self.check_protocol(response.headers())?;
        if response.status().is_success() {
            serde_json::from_slice(response.body())
                .map(Ok)
                .map_err(|_| Attempt::Foreign)
        } else {
            serde_json::from_slice(response.body())
                .map(Err)
                .map_err(|_| Attempt::Foreign)
        }
    }

    /// Connects for a request, which is sent by waiting for its response.
    async fn connect(&self, path: &str, body: Bytes) -> Result<Connection, Attempt> {
        let stream = UnixStream::connect(&self.socket).await.map_err(|error| {
            Attempt::NotSent(match error.kind() {
                ErrorKind::NotFound | ErrorKind::ConnectionRefused => None,
                _ => Some(error.to_string()),
            })
        })?;
        let (sender, connection) = hyper::client::conn::http1::handshake(TokioIo::new(stream))
            .await
            .map_err(|error| Attempt::NotSent(Some(error.to_string())))?;
        let task = tokio::spawn(connection);
        let mut request = Request::post(path);
        if let Some(token) = &self.token {
            request = request.header(AUTHORIZATION, format!("Bearer {token}"));
        }
        let request = request
            .header("host", "broker")
            .header("content-type", "application/json")
            .header(PROTOCOL_HEADER, self.build.protocol)
            .header(COMMIT_HEADER, &self.build.commit)
            .body(Full::new(body))
            .map_err(|error| Attempt::Definite(unavailable(&error.to_string())))?;
        Ok(Connection {
            sender,
            request,
            task,
        })
    }

    /// Says that nothing answered, for how long if it was tried for longer than once, and why, if
    /// there is more to say.
    fn no_answer(&self, waited: Duration, reason: Option<String>) -> Failure {
        let waited = if waited.is_zero() {
            String::new()
        } else {
            format!(" for {waited:?}")
        };
        let reason = reason.map_or_else(String::new, |reason| format!(" ({reason})"));
        unavailable(&format!(
            "no answer on {}{waited}{reason}.",
            self.shown_socket
        ))
    }

    /// Says how this one attempt went wrong.
    fn failed_attempt(&self, attempt: Attempt) -> Failure {
        match attempt {
            Attempt::Definite(failure) | Attempt::Older(failure) => failure,
            Attempt::Foreign => unavailable("what answered is not a broker daemon."),
            Attempt::NotSent(reason) => self.no_answer(Duration::ZERO, reason),
            Attempt::Lost | Attempt::Silent => self.no_answer(Duration::ZERO, None),
        }
    }

    /// Compares protocols before looking at anything else in the answer.
    fn check_protocol(&self, headers: &HeaderMap) -> Result<(), Attempt> {
        let header = |name| headers.get(name).and_then(|value| value.to_str().ok());
        let theirs: u32 = header(PROTOCOL_HEADER)
            .and_then(|value| value.parse().ok())
            .ok_or(Attempt::Foreign)?;
        let ours = self.build.protocol;
        if theirs == ours {
            return Ok(());
        }
        let message = format!(
            "this broker is {} (protocol {ours}), the daemon {} (protocol {theirs}).",
            self.build.short_commit(),
            paths::printable(build::short(header(COMMIT_HEADER).unwrap_or("unknown"))),
        );
        let failure = Failure::new(Word::VersionMismatch, message);
        Err(if ours > theirs {
            Attempt::Older(failure.next("tell your user to restart the daemon."))
        } else {
            Attempt::Definite(failure.next("run the command again."))
        })
    }
}

fn runtime() -> Result<Runtime, Failure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| unavailable(&error.to_string()))
}

fn unavailable(message: &str) -> Failure {
    Failure::new(Word::BrokerUnavailable, message).next("tell your user. Do not start a daemon.")
}
