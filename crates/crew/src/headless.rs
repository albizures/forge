//! Terminal headless on the host: the CLI runs the launcher detached, with no input and its output
//! appended to the Start's log, and tells from what happens at once whether it started.
use crate::{
    failure::{Failure, Word},
    paths, process,
    wire::starts::{Place, Settled},
};
use std::{
    ffi::OsString,
    fs::{DirBuilder, File, OpenOptions},
    io::ErrorKind,
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt},
        process::ExitStatusExt,
    },
    path::Path,
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

/// How often the CLI looks whether the launched process has ended.
const LOOK: Duration = Duration::from_millis(10);

/// What became of a launch.
pub(crate) struct Became {
    pub(crate) state: Settled,
    pub(crate) reason: Option<String>,
}

/// What to launch.
pub(crate) struct Launch<'a> {
    pub(crate) directory: &'a Path,
    pub(crate) start: &'a str,
    pub(crate) launcher: &'a Path,
    pub(crate) file: &'a Path,
    /// The Caller's environment with the Agent's variables.
    pub(crate) env: Vec<(OsString, OsString)>,
    /// How long after the launch an Agent that ends counts as never started.
    pub(crate) at_once: Duration,
}

/// Launches, reporting the Place handle as soon as it is known, and says what became of it. A
/// launch that fails before anything runs deletes the launch file. Fails only when the Place
/// handle could not be reported, with the Agent running.
pub(crate) fn launch(
    launch: &Launch<'_>,
    report: impl FnOnce(Place) -> Result<(), Failure>,
) -> Result<Became, Failure> {
    let log = match open_log(launch.directory, launch.start) {
        Ok(log) => log,
        Err(error) => {
            crate::launcher::remove(launch.file);
            return Ok(Became {
                state: Settled::Failed,
                reason: Some(format!("its log could not be opened ({error})")),
            });
        }
    };
    let logged = log.metadata().map(|metadata| metadata.len()).ok();
    let spawned = log.try_clone().and_then(|output| {
        Command::new(launch.launcher)
            .arg(launch.file)
            .env_clear()
            .envs(launch.env.iter().map(|(name, value)| (name, value)))
            .stdin(Stdio::null())
            .stdout(log)
            .stderr(output)
            .spawn()
    });
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            crate::launcher::remove(launch.file);
            return Ok(Became {
                state: Settled::Failed,
                reason: Some(format!("its launcher could not be run ({error})")),
            });
        }
    };
    // The launcher makes itself the leader of a new session and group before running anything.
    let group = i32::try_from(child.id()).map_err(|_| {
        Failure::new(
            Word::Unknown,
            "the launcher has no process id Linux could give.",
        )
    })?;
    let started = process::start_time(group).ok();
    report(Place {
        process_group: Some(group),
        process_started: started.clone(),
        ..Place::default()
    })?;
    if started.is_none() {
        return Ok(uncertain("its start time could not be read".to_owned()));
    }
    let deadline = Instant::now() + launch.at_once;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(ended_at_once(launch, logged, status)),
            Ok(None) if Instant::now() >= deadline => {
                return Ok(Became {
                    state: Settled::Started,
                    reason: None,
                });
            }
            Ok(None) => std::thread::sleep(LOOK),
            Err(error) => return Ok(uncertain(format!("it could not be watched ({error})"))),
        }
    }
}

/// An Agent that ended at once failed to start if it left nothing in its log; otherwise it ran,
/// and its log says what it did.
fn ended_at_once(launch: &Launch<'_>, logged: Option<u64>, status: ExitStatus) -> Became {
    let now = std::fs::metadata(
        launch
            .directory
            .join(paths::LOGS)
            .join(log_name(launch.start)),
    )
    .map(|metadata| metadata.len())
    .ok();
    match (logged, now) {
        (Some(before), Some(after)) if after == before => Became {
            state: Settled::Failed,
            reason: Some(format!(
                "it ended at once {}, and wrote nothing to its log",
                exit(status)
            )),
        },
        (Some(_), Some(_)) => Became {
            state: Settled::Started,
            reason: None,
        },
        _ => uncertain(format!(
            "it ended at once {}, and its log could not be read",
            exit(status)
        )),
    }
}

fn exit(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("with exit status {code}"),
        (None, Some(signal)) => format!("by signal {signal}"),
        (None, None) => format!("({status})"),
    }
}

fn uncertain(reason: String) -> Became {
    Became {
        state: Settled::Uncertain,
        reason: Some(reason),
    }
}

fn log_name(start: &str) -> String {
    format!("{start}.log")
}

/// The Start's log, owner-only, opened to append.
fn open_log(directory: &Path, start: &str) -> std::io::Result<File> {
    let logs = directory.join(paths::LOGS);
    match DirBuilder::new().mode(0o700).create(&logs) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => Err(error),
        _ => OpenOptions::new()
            .append(true)
            .create(true)
            .mode(0o600)
            .open(logs.join(log_name(start))),
    }
}
