//! The CLI's side of the socket. The CLI never starts a daemon and never opens the store: when no
//! daemon answers, it says why and who can start one.
use crate::{
    build::{self, Build},
    failure::{Failure, Word},
    limits::Limits,
    paths::{self, Env},
    wire::{COMMIT_HEADER, Operation, PROTOCOL_HEADER},
};
use http_body_util::{BodyExt, Full};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    client::conn::http1::SendRequest,
    header::HeaderMap,
};
use hyper_util::rt::TokioIo;
use std::{io::ErrorKind, path::PathBuf, time::Duration};
use tokio::{net::UnixStream, runtime::Runtime, task::JoinHandle, time::Instant};

/// Pause between attempts to reach a daemon.
const RETRY: Duration = Duration::from_millis(50);

/// What an Operator runs to start the daemon. Only forgeup, or whoever supervises it, starts one.
const START: &str = "Ask the Operator to run forgeup start crew.";

pub(crate) struct Client {
    socket: PathBuf,
    shown_socket: String,
    limits: Limits,
    build: Build,
}

/// How one attempt went wrong.
enum Attempt {
    /// The daemon never had the request: for this reason, or none if nothing listens.
    NotSent(Option<String>),
    /// The daemon may have had the request, but closed the connection before answering. It is
    /// never sent again.
    Lost,
    /// Something answered that cannot be a forge-crew daemon.
    Foreign,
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
        let socket = paths::client_socket(env).ok_or_else(|| {
            Failure::new(
                Word::DaemonUnavailable,
                format!("{} No daemon can be found.", paths::NO_DIRECTORY),
            )
        })?;
        Ok(Self {
            shown_socket: paths::shown(&socket, env),
            socket,
            limits,
            build: build.clone(),
        })
    }

    /// Sends a request, retrying for a bounded time while no daemon can be reached. Once a daemon
    /// has the request, its answer is waited for however long the operation takes, such as a
    /// one queued behind others. A request whose answer was lost is sent again only if it is
    /// [`Operation::REPEATABLE`].
    pub(crate) fn call<O: Operation>(&self, operation: &O) -> Result<O::Answer, Failure> {
        runtime()?.block_on(self.call_until_answered(operation))
    }

    async fn call_until_answered<O: Operation>(&self, operation: &O) -> Result<O::Answer, Failure> {
        let body = serde_json::to_vec(operation)
            .map(Bytes::from)
            .map_err(|error| Failure::new(Word::Unknown, error.to_string()))?;
        let waited = self.limits.unavailable;
        let deadline = Instant::now() + waited;
        // Whether a daemon may have had the request already.
        let mut lost = false;
        loop {
            let reason = match self.attempt::<O>(body.clone()).await {
                Ok(result) => return result,
                Err(Attempt::Definite(failure)) => return Err(failure),
                Err(Attempt::Foreign) => {
                    return Err(Failure::new(
                        Word::DaemonUnavailable,
                        format!(
                            "what answered on {} is not a forge-crew daemon.",
                            self.shown_socket
                        ),
                    ));
                }
                Err(Attempt::NotSent(reason)) => reason,
                // Sent again: the same request does nothing more.
                Err(Attempt::Lost) if O::REPEATABLE => {
                    if Instant::now() >= deadline {
                        return Err(self.lost());
                    }
                    lost = true;
                    None
                }
                Err(Attempt::Lost) => return Err(self.lost()),
            };
            let now = Instant::now();
            if now >= deadline {
                return Err(if lost {
                    self.lost()
                } else {
                    self.unreachable(waited, reason)
                });
            }
            tokio::time::sleep(RETRY.min(deadline - now)).await;
        }
    }

    async fn attempt<O: Operation>(
        &self,
        body: Bytes,
    ) -> Result<Result<O::Answer, Failure>, Attempt> {
        let mut connection = self.connect(O::PATH, body).await?;
        // No time limit: the daemon has the request, and may be doing it.
        let answer = async {
            let (parts, body) = connection.response().await?.into_parts();
            let body = body.collect().await?.to_bytes();
            Ok::<_, hyper::Error>(Response::from_parts(parts, body))
        };
        let response = answer.await.map_err(|_| Attempt::Lost)?;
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
        let request = Request::post(path)
            .header("host", "crew")
            .header("content-type", "application/json")
            .header(PROTOCOL_HEADER, self.build.protocol)
            .header(COMMIT_HEADER, &self.build.commit)
            .body(Full::new(body))
            .map_err(|error| Attempt::Definite(Failure::new(Word::Unknown, error.to_string())))?;
        Ok(Connection {
            sender,
            request,
            task,
        })
    }

    /// The daemon closed the connection after it may have had the request, as when it stopped or
    /// failed while doing it. Saying that no daemon runs would be wrong, and so would running the
    /// operation again unseen.
    fn lost(&self) -> Failure {
        Failure::new(
            Word::DaemonUnavailable,
            format!(
                "the daemon on {} closed the connection before answering, so the operation may have completed. Check with forgeup status, and look, such as with forge-crew identity key, before running it again.",
                self.shown_socket
            ),
        )
    }

    /// Says why no daemon could be reached: no socket, a stale socket, or another reason.
    fn unreachable(&self, waited: Duration, reason: Option<String>) -> Failure {
        let socket = &self.shown_socket;
        let why = match std::os::unix::net::UnixStream::connect(&self.socket).map_err(|e| e.kind())
        {
            Err(ErrorKind::NotFound) if reason.is_none() => {
                format!("no socket: there is no {socket}, so no daemon runs there.")
            }
            Err(ErrorKind::ConnectionRefused) if reason.is_none() => {
                format!("stale socket: the daemon that made {socket} no longer runs.")
            }
            _ => {
                let reason = reason.map_or_else(String::new, |reason| format!(" ({reason})"));
                format!("no daemon reached on {socket} for {waited:?}{reason}.")
            }
        };
        Failure::new(Word::DaemonUnavailable, format!("{why} {START}"))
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
        let older = if ours > theirs { "daemon" } else { "CLI" };
        let message = format!(
            "this forge-crew is {} (protocol {ours}), the daemon {} (protocol {theirs}). The {older} is older and must be replaced.",
            self.build.short_commit(),
            paths::printable(build::short(header(COMMIT_HEADER).unwrap_or("unknown"))),
        );
        Err(Attempt::Definite(Failure::new(
            Word::VersionMismatch,
            message,
        )))
    }
}

fn runtime() -> Result<Runtime, Failure> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|error| Failure::new(Word::Unknown, error.to_string()))
}
