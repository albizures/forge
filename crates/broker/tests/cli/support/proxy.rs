//! A proxy between CLI and daemon that loses answers.

use std::{
    io::{Read, Write},
    net::Shutdown,
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

/// What passed through the proxy.
pub struct Proxy {
    requests: Arc<AtomicUsize>,
    listening: Arc<AtomicUsize>,
}

impl Proxy {
    /// Listens on `socket`, passes every request to the daemon, waits for its answer, and loses
    /// the first `lose` of them.
    pub fn start(socket: &Path, daemon: &Path, lose: usize) -> Self {
        Self::route(socket, lose, {
            let daemon = daemon.to_owned();
            move |_| daemon.clone()
        })
    }

    /// The same, choosing a daemon for each request by how many came before it.
    pub fn route(
        socket: &Path,
        lose: usize,
        daemon: impl Fn(usize) -> std::path::PathBuf + Send + 'static,
    ) -> Self {
        let listener = UnixListener::bind(socket).unwrap();
        let requests = Arc::new(AtomicUsize::new(0));
        let counter = Arc::clone(&requests);
        let listening = Arc::new(AtomicUsize::new(0));
        let signs = Arc::clone(&listening);
        thread::spawn(move || {
            for client in listener.incoming() {
                let Ok(client) = client else { return };
                let before = counter.fetch_add(1, Ordering::SeqCst);
                let daemon = daemon(before);
                let signs = Arc::clone(&signs);
                thread::spawn(move || pass(client, &daemon, before < lose, &signs));
            }
        });
        Self {
            requests,
            listening,
        }
    }

    /// Returns once this many requests came.
    #[track_caller]
    pub fn until_requests(&self, expected: usize) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.requests() < expected {
            assert!(Instant::now() < deadline, "not {expected} requests came");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// Returns once the daemon has said to this many `notices --wait` that it listens for them.
    #[track_caller]
    pub fn until_listening(&self, expected: usize) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while self.listening.load(Ordering::SeqCst) < expected {
            assert!(Instant::now() < deadline, "not {expected} are listening");
            thread::sleep(Duration::from_millis(5));
        }
    }

    /// How many requests came.
    pub fn requests(&self) -> usize {
        self.requests.load(Ordering::SeqCst)
    }
}

/// The CLI opens a connection for each request, so one answer is all there is to pass.
fn pass(mut client: UnixStream, daemon: &Path, lose: bool, listening: &AtomicUsize) {
    let Ok(mut daemon) = UnixStream::connect(daemon) else {
        return;
    };
    let (mut from_client, mut to_daemon) =
        (client.try_clone().unwrap(), daemon.try_clone().unwrap());
    thread::spawn(move || {
        // Ends when either side closes, which is what this copies until.
        let _ = std::io::copy(&mut from_client, &mut to_daemon);
        let _ = to_daemon.shutdown(Shutdown::Write);
    });
    let mut buffer = [0; 16 * 1024];
    let mut listens = false;
    loop {
        // The daemon answers after its commit, so a lost answer is to something done.
        let read = daemon.read(&mut buffer).unwrap_or(0);
        if read == 0 || lose || client.write_all(&buffer[..read]).is_err() {
            break;
        }
        let sign = b"\"listening\"";
        if !listens && buffer[..read].windows(sign.len()).any(|part| part == sign) {
            listens = true;
            listening.fetch_add(1, Ordering::SeqCst);
        }
    }
    // Fails only if the client has already closed.
    let _ = client.shutdown(Shutdown::Both);
}
