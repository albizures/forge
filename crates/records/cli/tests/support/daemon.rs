//! The real daemon over a throwaway store, on a port it is known to own.
#![allow(dead_code)] // Each test binary uses the parts it needs.
use forge_records_server::{DaemonConfig, ManagedLaunchInputs, serve};
use std::{
    io::{Error, ErrorKind, Write},
    net::SocketAddr,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

pub struct RunningDaemon {
    address: SocketAddr,
    control: PathBuf,
    server: tokio::task::JoinHandle<Result<(), Error>>,
}

impl RunningDaemon {
    /// Serves `store` with its control files in `directory`.
    ///
    /// The daemon takes its port by number, so another process may take a free one first; that
    /// daemon fails and the next port is tried. The daemon creates its control socket only
    /// after it has bound its port, so the socket proves that `address` is this daemon's.
    pub async fn start(store: &Path, directory: &Path) -> Self {
        for _ in 0..10 {
            match Self::start_on(free_address(), store, directory).await {
                Ok(daemon) => return daemon,
                Err(error) if error.kind() == ErrorKind::AddrInUse => {}
                Err(error) => panic!("daemon did not start: {error}"),
            }
        }
        panic!("daemon found no free port");
    }

    async fn start_on(address: SocketAddr, store: &Path, directory: &Path) -> Result<Self, Error> {
        let control = directory.join("control.sock");
        assert!(
            !control.exists(),
            "another daemon uses {}",
            control.display()
        );
        let text = |path: &Path| path.to_str().unwrap().to_owned();
        let config = DaemonConfig::managed(ManagedLaunchInputs {
            bind_addr: address.to_string(),
            store_path: text(store),
            runtime_record_path: text(&directory.join("runtime.json")),
            lifecycle_control_endpoint: text(&control),
            lifecycle_credential: "credential".into(),
            daemon_instance_id: "instance".into(),
        })
        .unwrap();
        let server = tokio::spawn(serve(config));
        let deadline = Instant::now() + Duration::from_secs(30);
        while !control.exists() {
            if server.is_finished() {
                server.await.unwrap()?;
                panic!("daemon stopped before it was ready");
            }
            assert!(Instant::now() < deadline, "daemon is not ready in time");
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
        Ok(Self {
            address,
            control,
            server,
        })
    }

    pub fn rpc_url(&self) -> String {
        format!("http://{}/rpc", self.address)
    }

    /// Asks the daemon to shut down and waits until it has.
    pub async fn stop(mut self) {
        std::os::unix::net::UnixStream::connect(&self.control)
            .unwrap()
            .write_all(b"credential\n")
            .unwrap();
        tokio::time::timeout(Duration::from_secs(10), &mut self.server)
            .await
            .expect("daemon shuts down when asked")
            .unwrap()
            .unwrap();
        assert!(!self.control.exists());
    }
}

impl Drop for RunningDaemon {
    fn drop(&mut self) {
        self.server.abort();
    }
}

fn free_address() -> SocketAddr {
    std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
}
