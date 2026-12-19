//! An answer that comes as lines of JSON for as long as something goes on.
use super::{Attempt, Client, Connection};
use crate::failure::Failure;
use http_body_util::BodyExt;
use hyper::body::{Bytes, Incoming};
use serde::de::DeserializeOwned;
use tokio::time::{Instant, timeout_at};

pub(super) struct Events {
    body: Incoming,
    unfinished: Vec<u8>,
    /// Closed when this is dropped, which tells the daemon that its caller has gone.
    _connection: Connection,
}

impl Client {
    /// Asks for such an answer, or returns why it was refused before it began, as the token layer
    /// refuses.
    pub(super) async fn events(
        &self,
        path: &str,
        body: Vec<u8>,
        silent_at: Instant,
    ) -> Result<Result<Events, Failure>, Attempt> {
        let mut connection = self.connect(path, Bytes::from(body)).await?;
        let response = timeout_at(silent_at, connection.response())
            .await
            .map_err(|_| Attempt::Silent)?
            .map_err(|_| Attempt::Lost)?;
        self.check_protocol(response.headers())?;
        if response.status().is_success() {
            return Ok(Ok(Events {
                body: response.into_body(),
                unfinished: Vec::new(),
                _connection: connection,
            }));
        }
        let body = timeout_at(silent_at, response.into_body().collect())
            .await
            .map_err(|_| Attempt::Silent)?
            .map_err(|_| Attempt::Lost)?;
        serde_json::from_slice(&body.to_bytes())
            .map(Err)
            .map_err(|_| Attempt::Foreign)
    }
}

impl Events {
    /// The next one, unless the answer breaks off or nothing comes by then.
    pub(super) async fn next<E: DeserializeOwned>(
        &mut self,
        silent_at: Instant,
    ) -> Result<E, Attempt> {
        loop {
            if let Some(end) = self.unfinished.iter().position(|byte| *byte == b'\n') {
                let line: Vec<u8> = self.unfinished.drain(..=end).collect();
                return serde_json::from_slice(&line).map_err(|_| Attempt::Foreign);
            }
            let frame = timeout_at(silent_at, self.body.frame())
                .await
                .map_err(|_| Attempt::Silent)?;
            let Some(Ok(frame)) = frame else {
                return Err(Attempt::Lost);
            };
            self.unfinished
                .extend_from_slice(frame.data_ref().unwrap_or(&Bytes::new()));
        }
    }
}
