//! The shell of a new pane, as far as its process and its terminal go.
use rustix::{
    pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt},
    termios::{LocalModes, OptionalActions, tcgetattr, tcsetattr},
};
use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    os::{
        fd::OwnedFd,
        unix::{ffi::OsStrExt, fs::OpenOptionsExt},
    },
    process::{Child, Command, Stdio},
};

/// A process on a terminal of its own, which the test opened.
pub struct Shell {
    process: Child,
    terminal: File,
    _controller: OwnedFd,
}

impl Shell {
    /// One whose startup file still runs.
    pub fn starting() -> Self {
        let controller = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        grantpt(&controller).unwrap();
        unlockpt(&controller).unwrap();
        let name = ptsname(&controller, Vec::new()).unwrap();
        let terminal = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(rustix::fs::OFlags::NOCTTY.bits().cast_signed())
            .open(OsStr::from_bytes(name.as_bytes()))
            .unwrap();
        let process = Command::new("sleep")
            .arg("600")
            .stdin(terminal.try_clone().unwrap())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        Self {
            process,
            terminal,
            _controller: controller,
        }
    }

    pub fn at_prompt() -> Self {
        let shell = Self::starting();
        shell.show_prompt();
        shell
    }

    /// Takes input by itself from now on, as at a prompt.
    pub fn show_prompt(&self) {
        self.set(LocalModes::ICANON | LocalModes::ECHO, false);
    }

    pub fn set(&self, modes: LocalModes, on: bool) {
        let mut settings = tcgetattr(&self.terminal).unwrap();
        settings.local_modes.set(modes, on);
        tcsetattr(&self.terminal, OptionalActions::Now, &settings).unwrap();
    }

    pub fn pid(&self) -> u32 {
        self.process.id()
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        // Both fail only for a process that has already ended.
        let _ = self.process.kill();
        let _ = self.process.wait();
    }
}
