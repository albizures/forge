//! A fake Herdr endpoint that launches one Agent per request and bootstraps it with the real CLI.
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixListener,
    path::Path,
    process::Command,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

pub struct FakeHerdr {
    pub calls: Arc<Mutex<Vec<Value>>>,
    /// What each launched Agent bootstrapped while its launch was in flight.
    pub bootstraps: Arc<Mutex<Vec<Value>>>,
    stop: Arc<AtomicBool>,
    worker: Option<std::thread::JoinHandle<()>>,
}

impl FakeHerdr {
    pub fn new(socket: &Path) -> Self {
        let listener = UnixListener::bind(socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let calls: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let bootstraps: Arc<Mutex<Vec<Value>>> = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let worker = {
            let calls = calls.clone();
            let bootstraps = bootstraps.clone();
            let stop = stop.clone();
            std::thread::spawn(move || {
                while !stop.load(Ordering::SeqCst) {
                    let (mut stream, _) = match listener.accept() {
                        Ok(stream) => stream,
                        Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(Duration::from_millis(1));
                            continue;
                        }
                        Err(error) => panic!("{error}"),
                    };
                    let mut line = String::new();
                    BufReader::new(stream.try_clone().unwrap())
                        .read_line(&mut line)
                        .unwrap();
                    // Recorded before it is answered, so even a refused request is seen.
                    let request: Value = serde_json::from_str(&line).unwrap();
                    calls.lock().unwrap().push(request.clone());
                    let result = answer(&request, &calls, &bootstraps);
                    serde_json::to_writer(&mut stream, &json!({"result":result})).unwrap();
                    stream.write_all(b"\n").unwrap();
                }
            })
        };
        Self {
            calls,
            bootstraps,
            stop,
            worker: Some(worker),
        }
    }

    pub fn methods(&self) -> Vec<String> {
        self.calls
            .lock()
            .unwrap()
            .iter()
            .map(|call| call["method"].as_str().unwrap().to_owned())
            .collect()
    }

    pub fn calls_of(&self, method: &str) -> usize {
        self.methods().iter().filter(|name| *name == method).count()
    }
}

impl Drop for FakeHerdr {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let result = self.worker.take().unwrap().join();
        if !std::thread::panicking() {
            result.unwrap();
        }
    }
}

fn answer(request: &Value, calls: &Mutex<Vec<Value>>, bootstraps: &Mutex<Vec<Value>>) -> Value {
    match request["method"].as_str().unwrap() {
        "ping" => json!({"type":"pong","protocol":22}),
        "session.snapshot" => {
            json!({"type":"session_snapshot","snapshot":{"protocol":22,"schema_version":1,"workspaces":[]}})
        }
        "workspace.get" => json!({"workspace":{"workspace_id":"provider-workspace"}}),
        "tab.create" => json!({"tab":{"tab_id":"tab"},"root_pane":{"pane_id":"pane"}}),
        "agent.start" => json!({"type":"agent_started","agent":{
            "name":request["params"]["name"],"agent":"pi","workspace_id":"provider-workspace",
            "tab_id":"tab","pane_id":"pane","terminal_id":"terminal","agent_status":"unknown","launch_pending":true
        }}),
        "agent.get" => json!({"type":"agent_info","agent":{
            "name":request["params"]["target"],"agent":"pi","workspace_id":"provider-workspace",
            "tab_id":"tab","pane_id":"pane","terminal_id":"terminal","agent_status":"idle","interactive_ready":true
        }}),
        "agent.prompt" => {
            // Authenticate while the one-shot bootstrap delivery is still in flight.
            let env = {
                let calls = calls.lock().unwrap();
                calls.iter().rfind(|c| c["method"] == "tab.create").unwrap()["params"]["env"]
                    .as_object()
                    .unwrap()
                    .clone()
            };
            let cli = env["FORGE_ASSIGNMENT_FORGE_CLI"].as_str().unwrap();
            let mut command = Command::new(cli);
            command.args(["assignment", "bootstrap", "--json"]);
            for (key, value) in env {
                command.env(key, value.as_str().unwrap());
            }
            let output = command.output().unwrap();
            assert!(
                output.status.success(),
                "{}",
                String::from_utf8_lossy(&output.stderr)
            );
            let bootstrap: Value = serde_json::from_slice(&output.stdout).unwrap();
            bootstraps.lock().unwrap().push(bootstrap);
            json!({"type":"agent_prompted","agent":{
                "name":request["params"]["target"],"agent":"pi","workspace_id":"provider-workspace",
                "tab_id":"tab","pane_id":"pane","terminal_id":"terminal","agent_status":"working"
            }})
        }
        method => panic!("unexpected provider call {method}"),
    }
}
