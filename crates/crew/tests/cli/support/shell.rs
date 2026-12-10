//! The shell of a fake herdr pane, as far as its process and its terminal go.
use rustix::{
    io::{FdFlags, fcntl_setfd},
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
        Self::running(Command::new("sleep").arg("600"))
    }

    /// One at its prompt with a job in the background, which ends with its terminal.
    pub fn with_job() -> Self {
        let shell = Self::running(Command::new("sh").args(["-c", "exec 3<&0; cat <&3 & wait"]));
        shell.show_prompt();
        let children = format!("/proc/{0}/task/{0}/children", shell.pid());
        while std::fs::read_to_string(&children).unwrap().is_empty() {
            std::thread::yield_now();
        }
        shell
    }

    fn running(command: &mut Command) -> Self {
        let controller = openpt(OpenptFlags::RDWR | OpenptFlags::NOCTTY).unwrap();
        // So that the terminal ends with this, whatever runs on it.
        fcntl_setfd(&controller, FdFlags::CLOEXEC).unwrap();
        grantpt(&controller).unwrap();
        unlockpt(&controller).unwrap();
        let name = ptsname(&controller, Vec::new()).unwrap();
        let terminal = OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(rustix::fs::OFlags::NOCTTY.bits().cast_signed())
            .open(OsStr::from_bytes(name.as_bytes()))
            .unwrap();
        let process = command
            .stdin(terminal.try_clone().unwrap())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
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
