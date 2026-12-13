use super::peer::{PeerCredentials, is_served};
use axum::serve::Listener;
use tokio::net::{UnixListener, UnixStream, unix::SocketAddr};

/// Accepts connections from the daemon's own user and drops all others.
pub(super) struct OwnerOnly {
    listener: UnixListener,
    uid: u32,
}

impl OwnerOnly {
    pub(super) fn new(listener: UnixListener) -> Self {
        Self {
            listener,
            uid: rustix::process::geteuid().as_raw(),
        }
    }
}

impl Listener for OwnerOnly {
    type Io = UnixStream;
    type Addr = SocketAddr;

    async fn accept(&mut self) -> (Self::Io, Self::Addr) {
        loop {
            // Retries errors such as too many open files, after a pause.
            let (stream, address) = Listener::accept(&mut self.listener).await;
            let peer = stream.peer_cred().ok().map(|credentials| PeerCredentials {
                uid: credentials.uid(),
            });
            if is_served(peer.as_ref(), self.uid) {
                return (stream, address);
            }
            tracing::warn!(
                uid = peer.map(|peer| peer.uid),
                "refused another user's process"
            );
        }
    }

    fn local_addr(&self) -> std::io::Result<Self::Addr> {
        self.listener.local_addr()
    }
}
