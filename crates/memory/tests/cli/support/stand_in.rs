//! A stand-in for a program on the Callers' `PATH`, for what a script beside `forge-memory` calls.
//!
//! It records each command it is given and the folder it ran in. It answers the commands a test
//! scripted, refuses every other one as `usage`, and can hang: with a child of its own, ignoring
//! SIGTERM.

use super::World;
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
    sync::mpsc,
    thread,
    time::Duration,
};

pub struct StandIn {
    state: PathBuf,
}

impl StandIn {
    /// Puts one under this name on the `PATH` of this World's Callers.
    pub fn install(world: &World, program: &str) -> Self {
        let bin = world.bin();
        for needed in ["cat", "sleep"] {
            let link = bin.join(needed);
            if !link.exists() {
                symlink(system_program(needed), link).unwrap();
            }
        }
        let source = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/cli/support/stand-in.sh");
        symlink(source, bin.join(program)).unwrap();
        let state = world.root().join("stand-ins").join(program);
        fs::create_dir_all(&state).unwrap();
        Self { state }
    }

    /// Answers this command so from now on.
    pub fn answer(&self, command: &str, code: u8, stdout: &str, stderr: &str) {
        let file = |part: &str| self.state.join(format!("{command}.{part}"));
        fs::write(file("stdout"), stdout).unwrap();
        fs::write(file("stderr"), stderr).unwrap();
        fs::write(file("code"), format!("{code}\n")).unwrap();
    }

    /// Never answers this command. Returns what tells when it and its child are gone.
    pub fn hang(&self, command: &str) -> Hanging {
        fs::write(self.state.join(format!("{command}.hangs")), "").unwrap();
        let running = self.state.join("running");
        let made = Command::new(system_program("mkfifo"))
            .arg(&running)
            .status();
        assert!(made.unwrap().success());
        let (gone, is_gone) = mpsc::channel();
        // Reading ends once every process that opened it for writing has ended.
        thread::spawn(move || gone.send(fs::read(running)));
        Hanging { is_gone }
    }

    /// The commands it was given, in order.
    pub fn calls(&self) -> Vec<String> {
        let calls = fs::read_to_string(self.state.join("calls")).unwrap_or_default();
        calls.lines().map(str::to_owned).collect()
    }

    /// The folder its last command ran in.
    pub fn directory(&self) -> PathBuf {
        let directory = fs::read_to_string(self.state.join("directory")).unwrap();
        Path::new(directory.trim_end()).canonicalize().unwrap()
    }
}

pub struct Hanging {
    is_gone: mpsc::Receiver<std::io::Result<Vec<u8>>>,
}

impl Hanging {
    /// Asserts that the hanging program ran, and that neither it nor its child still does.
    #[track_caller]
    pub fn assert_gone(&self) {
        let ended = self.is_gone.recv_timeout(Duration::from_secs(10));
        ended.expect("it still runs, or never did").unwrap();
    }
}

/// A program of this machine, found on the test process's own `PATH`.
pub fn system_program(name: &str) -> PathBuf {
    let path = std::env::var_os("PATH").expect("a PATH");
    std::env::split_paths(&path)
        .map(|directory| directory.join(name))
        .find(|candidate| candidate.is_file())
        .unwrap_or_else(|| panic!("no {name} on PATH"))
}
