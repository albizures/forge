//! The CLI's side of the socket: a jsonrpsee client over HTTP on the daemon's Unix socket, so that
//! every call goes through the typed `#[rpc]` contract and no method name is written by hand.
//!
//! The CLI never starts a daemon and never opens the store. While no daemon can be reached it
//! retries for a bounded time, then says why and who can start one. Once a daemon has a request,
//! its answer is waited for without a time limit, and the request is never sent again.
use crate::{
    failure::{Failure, from_call},
    limits::Limits,
    paths::{self, Env},
};
use forge_records_rpc::{Build, COMMIT_HEADER, PROTOCOL_HEADER, RPC_PATH, short};
use http_body_util::{BodyExt, Full};
use hyper::{
    Request, Response,
    body::{Bytes, Incoming},
    client::conn::http1::SendRequest,
    header::HeaderMap,
};
use hyper_util::rt::TokioIo;
use jsonrpsee::core::{
    client::{BatchResponse, ClientT, Error},
    params::BatchRequestBuilder,
    traits::ToRpcParams,
};
use jsonrpsee::types::ErrorObjectOwned;
use serde::{Serialize, de::DeserializeOwned};
use serde_json::value::RawValue;
use std::{io::ErrorKind, path::PathBuf, time::Duration};
use tokio::{net::UnixStream, task::JoinHandle, time::Instant};

/// Pause between attempts to reach a daemon.
const RETRY: Duration = Duration::from_millis(50);

/// What an Operator runs to start the daemon. Only forgeup, or whoever supervises it, starts one.
const START: &str = "Ask the Operator to run forgeup start records.";

/// A connection to the daemon of the directory the environment names.
#[derive(Clone, Debug)]
pub struct Client {
    socket: PathBuf,
    shown_socket: String,
    limits: Limits,
    build: Build,
}

/// How one attempt went wrong.
enum Attempt {
    /// The daemon never had the request: for this reason, or none if nothing listens.
    NotSent(Option<String>),
    /// The daemon may have had the request, but closed the connection before answering.
    Lost,
    /// Something answered that cannot be a forge-records daemon.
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

/// One JSON-RPC call, as it is sent.
#[derive(Serialize)]
struct Call<'a> {
    jsonrpc: &'static str,
    id: u32,
    method: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    params: Option<Box<RawValue>>,
}

impl Client {
    /// The client of the daemon whose directory the environment names.
    ///
    /// # Errors
    ///
    /// Fails with `daemon-unavailable` when neither `FORGE_RECORDS_DIR` nor `HOME` names one.
    pub(crate) fn new(env: &Env, limits: Limits, build: &Build) -> Result<Self, Failure> {
        let directory = paths::directory(env).ok_or_else(|| {
            Failure::unavailable(format!("{} No daemon can be found.", paths::NO_DIRECTORY))
        })?;
        let socket = directory.join(paths::SOCKET);
        Ok(Self {
            shown_socket: paths::shown(&socket, env),
            socket,
            limits,
            build: build.clone(),
        })
    }

    /// The client of the daemon listening on `socket`, for tests that call the typed contract
    /// directly.
    #[must_use]
    pub fn on_socket(socket: PathBuf, limits: Limits, build: Build) -> Self {
        Self {
            shown_socket: paths::printable(&socket.display().to_string()),
            socket,
            limits,
            build,
        }
    }

    /// Sends one call and returns the answer's `result`, retrying for a bounded time while no
    /// daemon can be reached.
    async fn call<R: DeserializeOwned>(
        &self,
        method: &str,
        params: Option<Box<RawValue>>,
    ) -> Result<R, Error> {
        let body = serde_json::to_vec(&Call {
            jsonrpc: "2.0",
            id: 1,
            method,
            params,
        })
        .map(Bytes::from)
        .map_err(Error::ParseError)?;
        let answer = self.call_until_answered(body).await.map_err(transport)?;
        let mut answer: serde_json::Map<String, serde_json::Value> =
            serde_json::from_slice(&answer).map_err(|_| transport(self.foreign()))?;
        if let Some(error) = answer.remove("error") {
            let error: ErrorObjectOwned =
                serde_json::from_value(error).map_err(|_| transport(self.foreign()))?;
            return Err(Error::Call(error));
        }
        let result = answer
            .remove("result")
            .ok_or_else(|| transport(self.foreign()))?;
        serde_json::from_value(result).map_err(Error::ParseError)
    }

    async fn call_until_answered(&self, body: Bytes) -> Result<Bytes, Failure> {
        let waited = self.limits.unavailable;
        let deadline = Instant::now() + waited;
        loop {
            let reason = match self.attempt(body.clone()).await {
                Ok(answer) => return Ok(answer),
                Err(Attempt::Definite(failure)) => return Err(failure),
                Err(Attempt::Foreign) => return Err(self.foreign()),
                Err(Attempt::NotSent(reason)) => reason,
                Err(Attempt::Lost) => return Err(self.lost()),
            };
            let now = Instant::now();
            if now >= deadline {
                return Err(self.unreachable(waited, reason));
            }
            tokio::time::sleep(RETRY.min(deadline - now)).await;
        }
    }

    async fn attempt(&self, body: Bytes) -> Result<Bytes, Attempt> {
        let mut connection = self.connect(body).await?;
        // No time limit: the daemon has the request, and may be doing it.
        let answer = async {
            let (parts, body) = connection.response().await?.into_parts();
            let body = body.collect().await?.to_bytes();
            Ok::<_, hyper::Error>(Response::from_parts(parts, body))
        };
        let response = answer.await.map_err(|_| Attempt::Lost)?;
        self.check_protocol(response.headers())?;
        if response.status().is_success() {
            Ok(response.into_body())
        } else {
            Err(Attempt::Foreign)
        }
    }

    /// Connects for a request, which is sent by waiting for its response.
    async fn connect(&self, body: Bytes) -> Result<Connection, Attempt> {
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
        let request = Request::post(RPC_PATH)
            .header("host", "records")
            .header("content-type", "application/json")
            .header(PROTOCOL_HEADER, self.build.protocol)
            .header(COMMIT_HEADER, &self.build.commit)
            .body(Full::new(body))
            .map_err(|error| Attempt::Definite(Failure::unknown(error.to_string())))?;
        Ok(Connection {
            sender,
            request,
            task,
        })
    }

    fn foreign(&self) -> Failure {
        Failure::unavailable(format!(
            "what answered on {} is not a forge-records daemon.",
            self.shown_socket
        ))
    }

    /// The daemon closed the connection after it may have had the request, as when it stopped or
    /// failed while doing it. Saying that no daemon runs would be wrong, and so would running the
    /// operation again unseen.
    fn lost(&self) -> Failure {
        Failure::unavailable(format!(
            "the daemon on {} closed the connection before answering, so the operation may have completed. Check first, such as with forge-records record show, before running it again.",
            self.shown_socket
        ))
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
        Failure::unavailable(format!("{why} {START}"))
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
            "this forge-records is {} (protocol {ours}), the daemon {} (protocol {theirs}). The {older} is older and must be replaced.",
            self.build.short_commit(),
            paths::printable(short(header(COMMIT_HEADER).unwrap_or("unknown"))),
        );
        Err(Attempt::Definite(Failure::new(
            "version-mismatch",
            crate::failure::UNAVAILABLE,
            message,
        )))
    }
}

/// A client failure, carried through jsonrpsee's error to the CLI, which takes it out again.
fn transport(failure: Failure) -> Error {
    Error::Transport(Box::new(failure))
}

impl ClientT for Client {
    async fn notification<Params>(&self, method: &str, params: Params) -> Result<(), Error>
    where
        Params: ToRpcParams + Send,
    {
        // The contract has no notifications; a call whose result is ignored does the same.
        let params = params.to_rpc_params().map_err(Error::ParseError)?;
        self.call::<serde_json::Value>(method, params)
            .await
            .map(|_| ())
    }

    async fn request<R, Params>(&self, method: &str, params: Params) -> Result<R, Error>
    where
        R: DeserializeOwned,
        Params: ToRpcParams + Send,
    {
        let params = params.to_rpc_params().map_err(Error::ParseError)?;
        self.call(method, params).await
    }

    #[expect(
        clippy::unused_async_trait_impl,
        reason = "a ready future would hold the answer type, which need not be Send"
    )]
    async fn batch_request<'a, R>(
        &self,
        _batch: BatchRequestBuilder<'a>,
    ) -> Result<BatchResponse<'a, R>, Error>
    where
        R: DeserializeOwned + std::fmt::Debug + 'a,
    {
        // The contract makes one call at a time.
        Err(Error::HttpNotImplemented)
    }
}

/// Runs a typed call to its end and says what it came to.
pub(crate) async fn answer<T>(call: impl Future<Output = Result<T, Error>>) -> Result<T, Failure> {
    call.await.map_err(from_call)
}
