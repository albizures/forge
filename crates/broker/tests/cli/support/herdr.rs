//! A fake herdr, copied from Forge's test support. What it lists has the form that herdr 0.9.5 gave.

use super::Shell;
use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, ErrorKind, Write},
    os::unix::net::{UnixListener, UnixStream},
    path::Path,
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// Makes a line of an answer from a request. `None` leaves it unanswered, and no text ends the
/// connection.
type Answer = dyn Fn(&Value) -> Option<String> + Send + Sync;

struct State {
    protocol: u64,
    agents: Vec<Value>,
    requests: Vec<Value>,
    answer: Option<Arc<Answer>>,
    /// The shell in every pane, as a process.
    shell: Option<u32>,
    /// Whether an agent it is asked to start runs, and is listed.
    starting: bool,
    /// Connections left open without an answer.
    unanswered: Vec<UnixStream>,
    /// Connections accepted whose request is not yet recorded.
    unrecorded: usize,
    /// How many times it found no connection waiting to be accepted.
    idle: u64,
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
            shell: None,
            starting: true,
            unanswered: Vec::new(),
            unrecorded: 0,
            idle: 0,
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
                            lock(&state).unrecorded += 1;
                            serving.push(thread::spawn({
                                let state = Arc::clone(&state);
                                move || serve(stream, &state)
                            }));
                        }
                        Err(error) if error.kind() == ErrorKind::WouldBlock => {
                            lock(&state).idle += 1;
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

    /// Has this shell in every new pane.
    pub fn shell(&self, shell: &Shell) {
        self.shell_process(shell.pid());
    }

    pub fn shell_process(&self, process: u32) {
        lock(&self.state).shell = Some(process);
    }

    /// Answers this method with this error or result from now on, and others by itself.
    pub fn answer_to(&self, asked: &'static str, mut answer: Value) {
        answer["id"] = "broker".into();
        self.answer_if(move |request| (method(request) == asked).then(|| Some(answer.to_string())));
    }

    /// Answers what this answers, and others by itself.
    pub fn answer_to_if(&self, answer: impl Fn(&Value) -> Option<Value> + Send + Sync + 'static) {
        self.answer_if(move |request| answer(request).map(|answer| Some(answer.to_string())));
    }

    /// The same with no answer.
    pub fn leave_unanswered(&self, asked: &'static str) {
        self.answer_if(move |request| (method(request) == asked).then_some(None));
    }

    /// Ends the connection instead of answering this method.
    pub fn hang_up_on(&self, asked: &'static str) {
        self.answer_if(move |request| (method(request) == asked).then(|| Some(String::new())));
    }

    /// Answers a start with this, and ends the connection instead of answering this method.
    pub fn lose(&self, asked: &'static str, start: Value) {
        self.answer_if(move |request| match method(request).as_str() {
            "agent.start" => Some(Some(start.to_string())),
            method => (method == asked).then(|| Some(String::new())),
        });
    }

    /// Refuses this method with this code from now on.
    pub fn refuse(&self, asked: &'static str, code: &str) {
        self.answer_to(asked, json!({"error": {"code": code, "message": "no"}}));
    }

    /// Says from now on that the agent it was asked to start is in this state, without a session.
    pub fn started_is(&self, status: &'static str) {
        self.answer_if(move |request| {
            let mut agent = unidentified("w1:p7", status);
            agent["name"] = request["params"]["target"].clone();
            let result = json!({"type": "agent_info", "agent": agent});
            (method(request) == "agent.get")
                .then(|| Some(json!({"id": "broker", "result": result}).to_string()))
        });
    }

    /// Refuses this method once, with this code.
    pub fn refuse_once(&self, asked: &'static str, code: &'static str) {
        let refused = AtomicBool::new(false);
        self.answer_if(move |request| {
            let refuse = method(request) == asked && !refused.swap(true, Ordering::SeqCst);
            let refusal = json!({"id": "broker", "error": {"code": code, "message": "no"}});
            refuse.then(|| Some(refusal.to_string()))
        });
    }

    /// Answers this method only once what this returns is dropped.
    pub fn hold(&self, asked: &'static str) -> mpsc::Sender<()> {
        let (release, until) = mpsc::channel();
        let until = Mutex::new(until);
        self.before_answering(move |request| {
            if method(request) == asked {
                // Fails once nothing holds it.
                let _ = until.lock().unwrap().recv();
            }
        });
        release
    }

    /// Answers what this does not answer by itself.
    fn answer_if(&self, answer: impl Fn(&Value) -> Option<Option<String>> + Send + Sync + 'static) {
        let state = Arc::downgrade(&self.state);
        self.answer(move |request| {
            if let Some(answer) = answer(request) {
                return answer;
            }
            let state = state.upgrade()?;
            let answer = by_itself(&mut lock(&state), request);
            Some(answer)
        });
    }

    /// Returns once it was asked for this.
    #[track_caller]
    pub fn until_asked(&self, asked: &str) {
        self.until_asked_after(asked, 0);
    }

    /// Returns once it was asked for this, after that many other requests.
    #[track_caller]
    pub fn until_asked_after(&self, asked: &str, others: usize) {
        let deadline = Instant::now() + Duration::from_secs(30);
        while !self
            .methods()
            .iter()
            .skip(others)
            .any(|method| method == asked)
        {
            assert!(Instant::now() < deadline, "no {asked}");
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// From now on accepts to start agents, none of which runs.
    pub fn start_nothing(&self) {
        lock(&self.state).starting = false;
    }

    /// Runs and lists the agent it was asked to start once it is asked for this.
    pub fn start_once_asked(&self, asked: &'static str, status: &'static str) {
        let state = Arc::downgrade(&self.state);
        self.before_answering(move |request| {
            if let (true, Some(state)) = (method(request) == asked, state.upgrade()) {
                let mut state = lock(&state);
                let start = state
                    .requests
                    .iter()
                    .rfind(|request| method(request) == "agent.start");
                let session = chosen_session(&start.expect("a start")["params"]);
                state.agents = vec![claude(&session, "w1:p7", status)];
            }
        });
    }

    /// The parameters of every request for this method.
    pub fn params(&self, asked: &str) -> Vec<Value> {
        lock(&self.state)
            .requests
            .iter()
            .filter(|request| method(request) == asked)
            .map(|request| request["params"].clone())
            .collect()
    }

    /// The session ID chosen for the agent it was last asked to start.
    pub fn chosen_session(&self) -> String {
        chosen_session(self.params("agent.start").last().expect("a start"))
    }

    /// Every method it was asked for.
    pub fn methods(&self) -> Vec<String> {
        lock(&self.state).requests.iter().map(method).collect()
    }

    /// How many requests it had.
    pub fn requests(&self) -> usize {
        lock(&self.state).requests.len()
    }

    /// How many requests it had, once every connection already made to it is recorded. Call it
    /// only when whoever connects has stopped: a connection made later may be missed.
    #[track_caller]
    pub fn settled_requests(&self) -> usize {
        let idle = lock(&self.state).idle;
        let deadline = Instant::now() + Duration::from_secs(30);
        loop {
            {
                // Found nothing waiting since this was called, and recorded what it accepted.
                let state = lock(&self.state);
                if state.idle > idle && state.unrecorded == 0 {
                    return state.requests.len();
                }
            }
            assert!(Instant::now() < deadline, "herdr never settled");
            thread::sleep(Duration::from_millis(1));
        }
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
        lock(state).unrecorded -= 1;
        return;
    }
    let request: Value = serde_json::from_str(&line).unwrap();
    // Recorded before it is answered, so even one that is refused is seen.
    let answer = {
        let mut state = lock(state);
        state.requests.push(request.clone());
        state.unrecorded -= 1;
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

fn chosen_session(start: &Value) -> String {
    let args = start["args"].as_array().unwrap();
    let flag = args.iter().position(|arg| arg == "--session-id").unwrap();
    args[flag + 1].as_str().unwrap().to_owned()
}

fn start_agent(state: &mut State, params: &Value) -> Value {
    let pane = params["pane_id"].as_str().unwrap();
    if state.starting {
        let session = chosen_session(params);
        state.agents.push(match params["kind"].as_str().unwrap() {
            "claude" => claude(&session, pane, "unknown"),
            "pi" => pi(&session, pane, "working"),
            kind => panic!("unexpected agent {kind}"),
        });
    }
    json!({"type": "agent_started", "agent": {
        "terminal_id": "term_661710c86cd3315", "name": params["name"], "agent_status": "unknown",
        "workspace_id": "w1", "tab_id": "w1:t7", "pane_id": pane, "focused": false,
        "launch_pending": true, "state_change_seq": 0, "cwd": "/home/a", "revision": 1
    }, "argv": [params["kind"]]})
}

/// The agent it was asked to start, which is in no state yet unless it runs.
fn started(state: &State, params: &Value) -> Value {
    let start = state
        .requests
        .iter()
        .rfind(|request| request["params"]["name"] == params["target"])
        .expect("a start of this name");
    let session = chosen_session(&start["params"]);
    let running = state.agents.iter().find(|agent| {
        let id = agent["agent_session"]["value"].as_str();
        id.is_some_and(|id| id.contains(&session))
    });
    running.cloned().unwrap_or_else(|| {
        let mut agent = unidentified("w1:p7", "unknown");
        agent["name"] = params["target"].clone();
        agent["launch_pending"] = true.into();
        agent
    })
}

fn by_itself(state: &mut State, request: &Value) -> String {
    let protocol = state.protocol;
    let result = match method(request).as_str() {
        "ping" => json!({"type": "pong", "protocol": protocol, "version": "0.9.5"}),
        "agent.list" => json!({"type": "agent_list", "agents": state.agents}),
        "tab.create" => json!({"type": "tab_created", "tab": {
            "tab_id": "w1:t7", "workspace_id": "w1", "number": 7, "label": request["params"]["label"],
            "focused": false, "pane_count": 1, "agent_status": "unknown"
        }, "root_pane": {
            "pane_id": "w1:p7", "terminal_id": "term_661710c86cd3315", "workspace_id": "w1",
            "tab_id": "w1:t7", "focused": false, "cwd": "/home/a", "agent_status": "unknown",
            "revision": 0
        }}),
        "pane.process_info" => {
            let shell = state.shell.expect("a shell in the pane");
            json!({"type": "pane_process_info", "process_info": {
                "pane_id": "w1:p7", "shell_pid": shell, "foreground_process_group_id": shell,
                "foreground_processes": [{"pid": shell, "name": "zsh", "argv": ["/bin/zsh"],
                    "cmdline": "/bin/zsh", "cwd": "/home/a"}]
            }})
        }
        "agent.start" => start_agent(state, &request["params"]),
        "agent.get" => json!({"type": "agent_info", "agent": started(state, &request["params"])}),
        "pane.get" => json!({"type": "pane_info", "pane": {
            "pane_id": request["params"]["pane_id"], "terminal_id": "term_661710c86cd3315",
            "workspace_id": "w1", "tab_id": "w1:t7", "focused": false, "agent_status": "unknown",
            "revision": 0
        }}),
        "tab.get" => json!({"type": "tab_info", "tab": {
            "tab_id": request["params"]["tab_id"], "workspace_id": "w1", "number": 7,
            "label": "fixer", "focused": false, "pane_count": 1, "agent_status": "unknown"
        }}),
        "tab.close" => json!({"type": "ok"}),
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
