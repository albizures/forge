//! A fake herdr, copied from Forge's test support. What it lists has the form that herdr 0.9.5 gave.

use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, ErrorKind, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
    },
    thread,
    time::Duration,
};

/// Makes a line of an answer from a request. `None` leaves it unanswered, and no text ends the
/// connection.
type Answer = dyn Fn(&Value) -> Option<String> + Send + Sync;

struct State {
    protocol: u64,
    agents: Vec<Value>,
    requests: Vec<Value>,
    answer: Option<Arc<Answer>>,
    /// Connections left open without an answer.
    unanswered: Vec<UnixStream>,
}

/// Dropping it asserts that it served every request, and that none prompted an agent.
pub struct FakeHerdr {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl FakeHerdr {
    pub fn new(socket: &Path) -> Self {
        let listener = UnixListener::bind(socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let state = Arc::new(Mutex::new(State {
            protocol: 22,
            agents: Vec::new(),
            requests: Vec::new(),
            answer: None,
            unanswered: Vec::new(),
        }));
        let stop = Arc::new(AtomicBool::new(false));
        let worker = thread::spawn({
            let (state, stop) = (Arc::clone(&state), Arc::clone(&stop));
            move || {
                let mut serving = Vec::new();
                while !stop.load(Ordering::SeqCst) {
                    match listener.accept() {
                        // On its own, so that a slow answer delays no other.
                        Ok((stream, _)) => {
                            serving.push(thread::spawn({
                                let state = Arc::clone(&state);
                                move || serve(stream, &state)
                            }));
                        }
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            thread::sleep(Duration::from_millis(1));
                        }
                        Err(error) => panic!("{error}"),
                    }
                }
                for served in serving {
                    served.join().unwrap();
                }
            }
        });
        Self {
            state,
            stop,
            worker: Some(worker),
        }
    }

    /// Lists these agents from now on.
    pub fn list(&self, agents: impl IntoIterator<Item = Value>) {
        lock(&self.state).agents = agents.into_iter().collect();
    }

    /// Speaks another protocol from now on.
    pub fn speak(&self, protocol: u64) {
        lock(&self.state).protocol = protocol;
    }

    /// Answers with these lines from now on, or with nothing.
    pub fn answer(&self, answer: impl Fn(&Value) -> Option<String> + Send + Sync + 'static) {
        lock(&self.state).answer = Some(Arc::new(answer));
    }

    /// Answers by itself again.
    pub fn recover(&self) {
        lock(&self.state).answer = None;
    }

    /// Answers by itself again, but first does this for each request.
    pub fn before_answering(&self, act: impl Fn(&Value) + Send + Sync + 'static) {
        let state = Arc::downgrade(&self.state);
        self.answer(move |request| {
            act(request);
            let state = state.upgrade()?;
            let answer = by_itself(&mut lock(&state), request);
            Some(answer)
        });
    }

    /// Every method it was asked for.
    pub fn methods(&self) -> Vec<String> {
        lock(&self.state).requests.iter().map(method).collect()
    }

    /// How many requests it had.
    pub fn requests(&self) -> usize {
        lock(&self.state).requests.len()
    }
}

impl Drop for FakeHerdr {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let worked = self.worker.take().unwrap().join();
        if !thread::panicking() {
            worked.unwrap();
            assert!(!self.methods().contains(&"agent.prompt".to_owned()));
        }
    }
}

/// A Claude agent as herdr lists it.
pub fn claude(session: &str, pane: &str, status: &str) -> Value {
    listed(
        "claude",
        &json!({"source": "herdr:claude", "agent": "claude", "kind": "id", "value": session}),
        pane,
        status,
    )
}

/// A Pi agent as herdr lists it, by its session file.
pub fn pi(session: &str, pane: &str, status: &str) -> Value {
    let file =
        format!("/home/a/.pi/agent/sessions/--home-a--/2026-11-29T04-36-11-424Z_{session}.jsonl");
    listed(
        "pi",
        &json!({"source": "herdr:pi", "agent": "pi", "kind": "path", "value": file}),
        pane,
        status,
    )
}

/// An agent whose session herdr does not know.
pub fn unidentified(pane: &str, status: &str) -> Value {
    let mut agent = listed("claude", &Value::Null, pane, status);
    agent.as_object_mut().unwrap().remove("agent_session");
    agent
}

fn listed(vendor: &str, session: &Value, pane: &str, status: &str) -> Value {
    json!({
        "terminal_id": "term_66162d64ce6711", "name": "rc", "agent": vendor,
        "terminal_title": "\u{2733} Claude Code", "terminal_title_stripped": "Claude Code",
        "agent_status": status, "agent_session": session, "workspace_id": "w1", "tab_id": "w1:t1",
        "pane_id": pane, "focused": true, "interactive_ready": true, "state_change_seq": 4,
        "cwd": "/home/a", "foreground_cwd": "/home/a", "revision": 3
    })
}

fn serve(mut stream: UnixStream, state: &Mutex<State>) {
    let mut line = String::new();
    let mut reader = BufReader::new(stream.try_clone().unwrap());
    if reader.read_line(&mut line).unwrap() == 0 {
        return;
    }
    let request: Value = serde_json::from_str(&line).unwrap();
    // Recorded before it is answered, so even one that is refused is seen.
    let answer = {
        let mut state = lock(state);
        state.requests.push(request.clone());
        state.answer.clone()
    };
    let answer = match answer {
        Some(answer) => answer(&request),
        None => Some(by_itself(&mut lock(state), &request)),
    };
    match answer {
        Some(answer) if answer.is_empty() => {}
        // Fails only if the daemon has given up.
        Some(answer) => drop(stream.write_all(format!("{answer}\n").as_bytes())),
        None => lock(state).unanswered.push(stream),
    }
}

fn by_itself(state: &mut State, request: &Value) -> String {
    let protocol = state.protocol;
    let result = match method(request).as_str() {
        "ping" => json!({"type": "pong", "protocol": protocol, "version": "0.9.5"}),
        "agent.list" => json!({"type": "agent_list", "agents": state.agents}),
        method => panic!("unexpected request {method}"),
    };
    json!({"id": request["id"], "result": result}).to_string()
}

fn method(request: &Value) -> String {
    request["method"].as_str().unwrap().to_owned()
}

fn lock(state: &Mutex<State>) -> MutexGuard<'_, State> {
    state.lock().unwrap_or_else(PoisonError::into_inner)
}
