//! A fake herdr on a socket of its own. What it answers has the form herdr 0.9.5 (protocol 22)
//! gives. It opens one tab, `w1:t7` with pane `w1:p7`, and when asked to run a command in that
//! pane it runs it with `sh -c` in the tab's folder and environment, with the variables herdr
//! gives every pane, and then lists an agent of the program's Kind in the pane. It answers
//! `tab.close` only once every process it ran in the tab has ended; whether the real herdr waits
//! for them is not known. On cue it can refuse, lose answers, speak another protocol, keep the
//! pane's shell from its prompt (by the [`Shell`] it is given), run nothing, or drop the agent it
//! shows.

use super::Shell;
use rustix::process::Pid;
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    io::{BufRead, BufReader, ErrorKind, Write},
    os::unix::{
        net::{UnixListener, UnixStream},
        process::CommandExt,
    },
    path::Path,
    process::{Child, Command, Stdio},
    sync::{
        Arc, Mutex, MutexGuard, PoisonError,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

/// The pane the fake's tab has.
pub const PANE: &str = "w1:p7";
/// The fake's tab.
pub const TAB: &str = "w1:t7";

/// The longest it waits for what it ran in a tab to end.
const END: Duration = Duration::from_secs(30);

/// Makes a line of an answer from a request. `None` leaves it unanswered, and no text ends the
/// connection.
type Answer = dyn Fn(&Value) -> Option<String> + Send + Sync;

/// Given the process group of a command that has just been killed.
type Killed = dyn FnOnce(Pid) + Send;

struct State {
    protocol: u64,
    agents: Vec<Value>,
    requests: Vec<Value>,
    answer: Option<Arc<Answer>>,
    /// The shell in every pane, as a process.
    shell: Option<u32>,
    /// Whether a command it is asked to run runs, and shows an agent.
    running: bool,
    /// The environment a pane's shell has before the tab's own is added.
    base: BTreeMap<OsString, OsString>,
    /// The socket it listens on, which its panes are told.
    socket: OsString,
    /// What it ran, each leading its own process group.
    ran: Vec<Child>,
    /// Called once, when it has killed a command it ran and not yet waited for it to end.
    killed: Option<Box<Killed>>,
    /// Connections left open without an answer.
    unanswered: Vec<UnixStream>,
}

/// Dropping it ends what it ran.
pub struct FakeHerdr {
    state: Arc<Mutex<State>>,
    stop: Arc<AtomicBool>,
    worker: Option<thread::JoinHandle<()>>,
}

impl FakeHerdr {
    /// Listens on this socket; what it runs has this environment, and the tab's.
    pub fn new(socket: &Path, base: BTreeMap<OsString, OsString>) -> Self {
        let listener = UnixListener::bind(socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        let state = Arc::new(Mutex::new(State {
            protocol: 22,
            agents: Vec::new(),
            requests: Vec::new(),
            answer: None,
            shell: None,
            running: true,
            base,
            socket: socket.as_os_str().to_owned(),
            ran: Vec::new(),
            killed: None,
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
                        Ok((stream, _)) => serving.push(thread::spawn({
                            let state = Arc::clone(&state);
                            move || serve(stream, &state)
                        })),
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

    /// Speaks another protocol from now on.
    pub fn speak(&self, protocol: u64) {
        lock(&self.state).protocol = protocol;
    }

    /// Has this shell in every new pane.
    pub fn shell(&self, shell: &Shell) {
        lock(&self.state).shell = Some(shell.pid());
    }

    /// From now on accepts to run commands, none of which runs or shows an agent.
    pub fn run_nothing(&self) {
        lock(&self.state).running = false;
    }

    /// Shows no agent from now on, as when the Agent in a pane has ended.
    pub fn drop_agents(&self) {
        lock(&self.state).agents.clear();
    }

    /// Shows an agent of this Kind in its pane from now on.
    pub fn show_agent(&self, kind: &str) {
        lock(&self.state).agents.push(agent(kind, PANE, "working"));
    }

    /// Answers this method with this line from now on.
    pub fn answer_with(&self, asked: &'static str, line: &str) {
        let line = line.to_owned();
        self.answer_if(move |request| (method(request) == asked).then(|| Some(line.clone())));
    }

    /// Refuses this method with this code from now on.
    pub fn refuse(&self, asked: &'static str, code: &str) {
        let refusal = json!({"id": "crew", "error": {"code": code, "message": "no"}}).to_string();
        self.answer_if(move |request| (method(request) == asked).then(|| Some(refusal.clone())));
    }

    /// Refuses this method with this code from now on, each time only once what this returns is
    /// dropped.
    pub fn refuse_when_released(&self, asked: &'static str, code: &str) -> mpsc::Sender<()> {
        let (release, until) = mpsc::channel::<()>();
        let until = Mutex::new(until);
        let refusal = json!({"id": "crew", "error": {"code": code, "message": "no"}}).to_string();
        self.answer_if(move |request| {
            (method(request) == asked).then(|| {
                // Fails once nothing holds it.
                let _ = until.lock().unwrap().recv();
                Some(refusal.clone())
            })
        });
        release
    }

    /// Ends the connection instead of answering this method, having done nothing.
    pub fn hang_up_on(&self, asked: &'static str) {
        self.answer_if(move |request| (method(request) == asked).then(|| Some(String::new())));
    }

    /// Answers what this does not answer by itself.
    fn answer_if(&self, answer: impl Fn(&Value) -> Option<Option<String>> + Send + Sync + 'static) {
        let state = Arc::downgrade(&self.state);
        lock(&self.state).answer = Some(Arc::new(move |request| {
            if let Some(answer) = answer(request) {
                return answer;
            }
            let state = state.upgrade()?;
            let answer = by_itself(&mut lock(&state), request);
            Some(answer)
        }));
    }

    /// Calls this once, with the process group of a command it ran, when it has killed that group
    /// and not yet waited for it to end. A process put into the group then is one that outlives
    /// being killed.
    pub fn when_killed(&self, call: impl FnOnce(Pid) + Send + 'static) {
        lock(&self.state).killed = Some(Box::new(call));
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

    /// Every method it was asked for.
    pub fn methods(&self) -> Vec<String> {
        lock(&self.state).requests.iter().map(method).collect()
    }
}

impl Drop for FakeHerdr {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let worked = self.worker.take().unwrap().join();
        let ended = end_ran(&mut lock(&self.state));
        if !thread::panicking() {
            worked.unwrap();
            ended.unwrap();
        }
    }
}

/// An agent as herdr lists it, in a pane.
pub fn agent(kind: &str, pane: &str, status: &str) -> Value {
    json!({
        "terminal_id": "term_66162d64ce6711", "name": null, "agent": kind,
        "terminal_title": "Claude Code", "terminal_title_stripped": "Claude Code",
        "agent_status": status, "agent_session": null, "workspace_id": "w1", "tab_id": TAB,
        "pane_id": pane, "focused": false, "interactive_ready": true, "state_change_seq": 4,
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
        // Fails only if the CLI has given up.
        Some(answer) => drop(stream.write_all(format!("{answer}\n").as_bytes())),
        None => lock(state).unanswered.push(stream),
    }
}

/// Runs the text typed into the pane as its shell would, and shows the agent it starts.
fn run_in_pane(state: &mut State, params: &Value) {
    assert_eq!(params["keys"], json!(["Enter"]), "{params}");
    if !state.running {
        return;
    }
    let text = params["text"].as_str().unwrap();
    let tab = state
        .requests
        .iter()
        .rfind(|request| method(request) == "tab.create")
        .expect("a tab")["params"]
        .clone();
    let env = tab["env"].as_object().unwrap().iter();
    let child = Command::new("/bin/sh")
        .args(["-c", text])
        .env_clear()
        .envs(&state.base)
        // What herdr gives every pane.
        .env("HERDR_ENV", "1")
        .env("HERDR_SOCKET_PATH", &state.socket)
        .env("HERDR_PANE_ID", PANE)
        .envs(env.map(|(name, value)| (name, value.as_str().unwrap())))
        .current_dir(tab["cwd"].as_str().unwrap())
        .process_group(0)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    state.ran.push(child);
    // herdr names an agent by its program, which is the launcher's name.
    let program = text.split_whitespace().next().unwrap().trim_matches('\'');
    let kind = Path::new(program).file_name().unwrap().to_str().unwrap();
    state.agents.push(agent(kind, PANE, "working"));
}

/// Ends what runs in the tab, as herdr does when it closes it, and returns only once all of it has
/// ended. Whether the real herdr waits for that before it answers is not known.
fn close_tab(state: &mut State) {
    end_ran(state).unwrap();
    state.agents.clear();
}

/// Ends everything it ran, and forgets it. An error says what had not ended in time.
fn end_ran(state: &mut State) -> Result<(), String> {
    // Every one is ended, even after one that did not end in time.
    let ended: Vec<_> = state
        .ran
        .drain(..)
        .map(|child| end(child, &mut state.killed))
        .collect();
    ended.into_iter().collect()
}

/// Ends a command it ran, and returns once no process of its group runs.
fn end(mut child: Child, killed: &mut Option<Box<Killed>>) -> Result<(), String> {
    let group = Pid::from_child(&child);
    // It may have ended since.
    let _ = rustix::process::kill_process_group(group, rustix::process::Signal::KILL);
    // Before the leader is waited for, which until then keeps the group there to be joined.
    if let Some(killed) = killed.take() {
        killed(group);
    }
    let _ = child.wait();
    // The rest of the group, such as the fake Kind, may still be dying after its leader.
    let deadline = Instant::now() + END;
    while group_runs(group) {
        if Instant::now() >= deadline {
            return Err(format!(
                "process group {group}, which the fake herdr ran in its tab, was killed but has \
                 not ended"
            ));
        }
        thread::sleep(Duration::from_millis(1));
    }
    Ok(())
}

/// Whether any process of the group still runs. A zombie does not: one whose parent has ended may
/// never be reaped, where nothing reaps orphans.
fn group_runs(group: Pid) -> bool {
    fs::read_dir("/proc").unwrap().any(|entry| {
        // Not every entry is a process, and one that ended since the listing has no stat.
        let Ok(stat) = fs::read_to_string(entry.unwrap().path().join("stat")) else {
            return false;
        };
        let Some((_, rest)) = stat.rsplit_once(')') else {
            return false;
        };
        // The state, the parent and the process group.
        let fields: Vec<&str> = rest.split_whitespace().take(3).collect();
        fields[2] == group.to_string() && !matches!(fields[0], "Z" | "X")
    })
}

fn by_itself(state: &mut State, request: &Value) -> String {
    let protocol = state.protocol;
    let result = match method(request).as_str() {
        "ping" => json!({"type": "pong", "protocol": protocol, "version": "0.9.5"}),
        "agent.list" => json!({"type": "agent_list", "agents": state.agents}),
        "tab.create" => json!({"type": "tab_created", "tab": {
            "tab_id": TAB, "workspace_id": "w1", "number": 7, "label": request["params"]["label"],
            "focused": false, "pane_count": 1, "agent_status": "unknown"
        }, "root_pane": {
            "pane_id": PANE, "terminal_id": "term_661710c86cd3315", "workspace_id": "w1",
            "tab_id": TAB, "focused": false, "cwd": "/home/a", "agent_status": "unknown",
            "revision": 0
        }}),
        "pane.process_info" => {
            let shell = state.shell.expect("a shell in the pane");
            json!({"type": "pane_process_info", "process_info": {
                "pane_id": PANE, "shell_pid": shell, "foreground_process_group_id": shell,
                "foreground_processes": [{"pid": shell, "name": "zsh", "argv": ["/bin/zsh"],
                    "cmdline": "/bin/zsh", "cwd": "/home/a"}]
            }})
        }
        "pane.send_input" => {
            run_in_pane(state, &request["params"]);
            json!({"type": "ok"})
        }
        "pane.get" => json!({"type": "pane_info", "pane": {
            "pane_id": request["params"]["pane_id"], "terminal_id": "term_661710c86cd3315",
            "workspace_id": "w1", "tab_id": TAB, "focused": false, "agent_status": "unknown",
            "revision": 0
        }}),
        "tab.get" => json!({"type": "tab_info", "tab": {
            "tab_id": request["params"]["tab_id"], "workspace_id": "w1", "number": 7,
            "label": "fixer", "focused": false, "pane_count": 1, "agent_status": "unknown"
        }}),
        "tab.close" => {
            close_tab(state);
            json!({"type": "ok"})
        }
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
