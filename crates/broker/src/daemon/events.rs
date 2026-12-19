//! Answers that come as lines of JSON for as long as something goes on.
use axum::{
    body::{Body, Bytes, HttpBody},
    response::{IntoResponse, Response},
};
use hyper::body::Frame;
use serde::Serialize;
use std::{
    convert::Infallible,
    pin::Pin,
    task::{Context, Poll},
};
use tokio::sync::{mpsc, watch};

/// Tells a caller how things are while it waits for the last event.
pub(super) struct Teller(mpsc::Sender<Bytes>);

impl Teller {
    /// Says this, unless the caller has yet to take what was said last.
    pub(super) fn tell<E: Serialize>(&self, event: &E) {
        if let Ok(line) = line(event) {
            let _ = self.0.try_send(line);
        }
    }
}

/// Answers with what `run` tells and then with the event it returns. It is dropped unfinished if
/// its caller goes or the daemon stops. Then the answer breaks off, and the caller asks the next
/// daemon.
pub(super) fn answer<E, F>(
    mut stopping: watch::Receiver<()>,
    run: impl FnOnce(Teller) -> F,
) -> Response
where
    E: Serialize + Send,
    F: Future<Output = E> + Send + 'static,
{
    let (events, body) = mpsc::channel(1);
    let running = run(Teller(events.clone()));
    tokio::spawn(async move {
        let last = tokio::select! {
            last = running => last,
            () = events.closed() => return,
            _ = stopping.changed() => return,
        };
        if let Ok(line) = line(&last) {
            tokio::select! {
                // Fails only if the caller has gone.
                _ = events.send(line) => {}
                _ = stopping.changed() => {}
            }
        }
    });
    Body::new(Events(body)).into_response()
}

fn line<E: Serialize>(event: &E) -> Result<Bytes, serde_json::Error> {
    let mut line = serde_json::to_vec(event)?;
    line.push(b'\n');
    Ok(line.into())
}

/// Lines as they come. Dropped when the connection closes.
struct Events(mpsc::Receiver<Bytes>);

impl HttpBody for Events {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        context: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.0
            .poll_recv(context)
            .map(|line| line.map(|line| Ok(Frame::data(line))))
    }
}
