//! A daemon as its own process, for what only a process shows: its log, signals and exit code.

use super::{Caller, Ran};
use std::{
    io::{BufRead, BufReader, Read},
    process::{Child, Command, Stdio},
    sync::mpsc,
    thread,
    time::Duration,
};

const START: Duration = Duration::from_secs(30);

pub struct DaemonProcess {
    child: Child,
    log: Option<thread::JoinHandle<String>>,
}

impl DaemonProcess {
    /// Runs `forge-records daemon run` with these further arguments, and returns once it has started.
    pub fn start(caller: &Caller, args: &[&str]) -> Self {
        Self::spawn(caller.command(&[&["daemon", "run"], args].concat()))
    }

    /// The same for a command that comes down to one.
    pub fn spawn(mut command: Command) -> Self {
        let mut child = command
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let mut stderr = BufReader::new(child.stderr.take().unwrap());
        let (started, has_started) = mpsc::channel();
        let log = thread::spawn(move || {
            let mut log = String::new();
            while !log.contains(" started ") {
                if stderr.read_line(&mut log).unwrap() == 0 {
                    return log;
                }
            }
            started.send(()).unwrap();
            stderr.read_to_string(&mut log).unwrap();
            log
        });
        if has_started.recv_timeout(START).is_err() {
            child.kill().unwrap();
            child.wait().unwrap();
            panic!("the daemon did not start: {}", log.join().unwrap());
        }
        Self {
            child,
            log: Some(log),
        }
    }

    /// Its process id.
    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// Stops it as systemd does, and returns its exit and its log.
    pub fn terminate(self) -> Ran {
        self.signal(rustix::process::Signal::TERM)
    }

    /// Stops it as Ctrl-C in a terminal does, and returns its exit and its log.
    pub fn interrupt(self) -> Ran {
        self.signal(rustix::process::Signal::INT)
    }

    fn signal(mut self, signal: rustix::process::Signal) -> Ran {
        let pid = rustix::process::Pid::from_child(&self.child);
        rustix::process::kill_process(pid, signal).unwrap();
        let code = self.child.wait().unwrap().code().expect("an exit code");
        Ran {
            code,
            stdout: String::new(),
            stderr: self.log.take().unwrap().join().unwrap(),
        }
    }

    /// Kills it without warning.
    pub fn kill(mut self) {
        self.child.kill().unwrap();
        self.child.wait().unwrap();
    }
}

impl Drop for DaemonProcess {
    fn drop(&mut self) {
        // Both fail only for a process that has already ended.
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
