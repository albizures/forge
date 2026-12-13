//! Running a Project's Setup Hook where the caller is, not in the daemon: `/bin/sh -c <hook>` in
//! the Managed Worktree, with the caller's own environment plus the `FORGE_WORKSPACES_*`
//! variables, its output streamed to standard error and no time limit. Success is reported to the
//! daemon, which makes the worktree `ready`; anything else, the caller's death included, leaves it
//! `hook-pending`.
//!
//! Nothing stops two callers from running the hook in one worktree at once: one Worktree Id
//! belongs to one caller.
use super::{Caller, Stopped};
use crate::{
    failure::{Failure, Word},
    paths::{Env, printable},
    suggest,
    wire::{
        scope::Scope,
        worktree::{HookSucceeded, SetupHook, Worktree},
    },
};
use std::{
    io::{self, Read, Write},
    path::Path,
    process::{Command, ExitStatus, Stdio},
    sync::mpsc,
    time::Duration,
};

/// The shell, by its absolute path: the caller's `PATH` need not hold one.
const SHELL: &str = "/bin/sh";

/// How long output is still awaited after the hook ended, from something it left running that
/// holds its output open.
const AFTER_EXIT: Duration = Duration::from_millis(200);

/// Runs the hook in the worktree and, when it succeeds, has the daemon make the worktree `ready`.
/// Returns the worktree as the daemon then answered.
pub(super) fn run(
    caller: &mut Caller<'_>,
    hook: &SetupHook,
    worktree: &Worktree,
) -> Result<Worktree, Stopped> {
    let ended = match stream(caller.env, hook, Path::new(&worktree.path), caller.stderr) {
        Ok(status) if status.success() => None,
        Ok(status) => Some(status.to_string()),
        Err(error) => Some(format!("it could not be run: {error}")),
    };
    if let Some(ended) = ended {
        return Err(failed(worktree, &ended).into());
    }
    Ok(caller.client()?.call(&HookSucceeded {
        // The worktree's own Workspace: another may have linked the Project while the hook ran.
        scope: Scope {
            workspace: Some(worktree.workspace.to_string()),
            ..caller.scope()?
        },
        project: worktree.project.to_string(),
        id: worktree.id.to_string(),
    })?)
}

fn failed(worktree: &Worktree, ended: &str) -> Failure {
    let failure = Failure::new(
        Word::SetupHookFailed,
        format!(
            "the Setup Hook of the Project {} failed in the Managed Worktree {} ({ended}). It stays hook-pending; fix the hook and run create again.",
            worktree.project, worktree.id
        ),
    );
    match &worktree.branch {
        Some(branch) => failure.hint(suggest::in_workspace(
            &worktree.workspace,
            &[
                "worktree",
                "create",
                worktree.project.as_str(),
                worktree.id.as_str(),
                "--branch",
                &printable(branch),
            ],
        )),
        None => failure,
    }
}

/// What the hook did, as the threads watching it see it.
enum Event {
    Output(Vec<u8>),
    Ended(io::Result<ExitStatus>),
}

/// Runs the hook, copying its standard output and standard error, in the order it wrote them,
/// into `output`, and returns how it ended.
fn stream(
    env: &Env,
    hook: &SetupHook,
    directory: &Path,
    output: &mut dyn Write,
) -> io::Result<ExitStatus> {
    let (mut reader, writer) = io::pipe()?;
    // The command, holding the pipe's other copies, is dropped once the hook has started, so that
    // the pipe ends when the hook and whatever it started close it.
    let mut child = Command::new(SHELL)
        .arg("-c")
        .arg(&hook.command)
        .env_clear()
        .envs(env)
        .envs(&hook.variables)
        .current_dir(directory)
        .stdin(Stdio::null())
        .stdout(writer.try_clone()?)
        .stderr(writer)
        .spawn()?;
    let (sender, events) = mpsc::channel();
    let copied = sender.clone();
    std::thread::spawn(move || {
        let mut buffer = [0; 8192];
        loop {
            match reader.read(&mut buffer) {
                Ok(0) => break,
                Ok(read) => {
                    if copied.send(Event::Output(buffer[..read].to_vec())).is_err() {
                        break;
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
    });
    std::thread::spawn(move || {
        let _ = sender.send(Event::Ended(child.wait()));
    });
    let mut ended = None;
    loop {
        let event = match ended {
            None => events.recv().ok(),
            // Its output usually ends with it; a process it left running may keep it open.
            Some(_) => events.recv_timeout(AFTER_EXIT).ok(),
        };
        match event {
            Some(Event::Output(bytes)) => {
                // A hook is not stopped because its output cannot be shown.
                let _ = output.write_all(&bytes).and_then(|()| output.flush());
            }
            Some(Event::Ended(status)) => ended = Some(status),
            None => break,
        }
    }
    ended.unwrap_or_else(|| Err(io::Error::other("its end was not seen")))
}
