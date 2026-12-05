//! Running `systemctl`, `journalctl` and `loginctl`. Tests put a fake in its place.

use std::{
    io::{self, Write},
    process::Stdio,
    time::Duration,
};

/// What a finished command said.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CommandOutput {
    /// Whether it exited 0.
    pub(crate) success: bool,
    /// Its exit status, as shown to the Operator.
    pub(crate) status: String,
    /// Its standard output.
    pub(crate) stdout: String,
    /// Its standard error.
    pub(crate) stderr: String,
}

/// Runs a program with an explicit argument list.
pub(crate) trait CommandRunner {
    /// Runs it to the end and returns what it said.
    ///
    /// # Errors
    ///
    /// It couldn't be run, or didn't finish in time.
    fn output(&self, program: &str, args: &[String]) -> Result<CommandOutput, String>;

    /// Runs it with its standard output copied to `out` as it comes, until it exits.
    ///
    /// # Errors
    ///
    /// It couldn't be run, or failed; the message holds what it said on standard error.
    fn stream(&self, program: &str, args: &[String], out: &mut dyn Write) -> Result<(), String>;
}

/// The real programs, found on the process's PATH.
pub(crate) struct Processes {
    /// How long one [`CommandRunner::output`] may take. `disable --now` waits for the daemon to
    /// stop, which the template gives 35 seconds.
    pub(crate) limit: Duration,
}

impl CommandRunner for Processes {
    fn output(&self, program: &str, args: &[String]) -> Result<CommandOutput, String> {
        let mut command = tokio::process::Command::new(program);
        command
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .kill_on_drop(true);
        let finished = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map(|runtime| {
                runtime.block_on(async { tokio::time::timeout(self.limit, command.output()).await })
            });
        match finished {
            Err(error) | Ok(Ok(Err(error))) => Err(format!("{program} could not run ({error})")),
            Ok(Err(_)) => Err(format!("{program} did not finish within {:?}", self.limit)),
            Ok(Ok(Ok(output))) => Ok(CommandOutput {
                success: output.status.success(),
                status: output.status.to_string(),
                stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
                stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
            }),
        }
    }

    fn stream(&self, program: &str, args: &[String], out: &mut dyn Write) -> Result<(), String> {
        let mut child = std::process::Command::new(program)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| format!("{program} could not run ({error})"))?;
        let copied = child
            .stdout
            .take()
            .map_or(Ok(0), |mut stdout| io::copy(&mut stdout, out));
        let said = child.stderr.take().map(io::read_to_string);
        let status = child
            .wait()
            .map_err(|error| format!("{program} could not be waited for ({error})"))?;
        copied.map_err(|error| format!("could not write {program}'s output ({error})"))?;
        if status.success() {
            return Ok(());
        }
        let said = said.and_then(Result::ok).unwrap_or_default();
        Err(failure(program, args, &status.to_string(), &said))
    }
}

/// Says that a command failed, with what it said on one line.
pub(crate) fn failure(program: &str, args: &[String], status: &str, said: &str) -> String {
    let said: Vec<&str> = said.split_whitespace().collect();
    let said = if said.is_empty() {
        String::new()
    } else {
        format!(": {}", said.join(" "))
    };
    format!("{program} {} failed ({status}{said})", args.join(" "))
}
