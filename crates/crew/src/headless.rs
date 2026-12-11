//! Terminal headless on the host: the CLI runs the launcher detached, with no input and its output
//! appended to the Start's log, and tells from what happens at once whether it started. `stop`
//! ends its process group.
use crate::{
    failure::{Failure, Word},
    paths, process,
    wire::starts::{Place, Settled},
};
use rustix::process::Signal;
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
    /// For a Workshop: how the daemon reaches it, and how long it may take.
    pub(crate) workshop: Option<WorkshopLaunch>,
}

/// A headless launch in a Workshop.
pub(crate) struct WorkshopLaunch {
    /// How the daemon reaches the workshop later.
    pub(crate) place: Place,
    /// How long the launch may take until the Agent's process group inside is named.
    pub(crate) wait: Duration,
}

/// Launches, reporting the Place handle as soon as it is known, and says what became of it. A
/// launch that fails before anything runs deletes the launch file. Fails only when the Place
/// handle could not be reported, with the Agent running.
pub(crate) fn launch(
    launch: &Launch<'_>,
    report: impl FnMut(Place) -> Result<(), Failure>,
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
    // Its length before the launch; an error is kept for the reason of what cannot be told.
    let logged = log
        .metadata()
        .map(|metadata| metadata.len())
        .map_err(|error| error.to_string());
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
    let started = process::start_time(group);
    let mut report = report;
    report(Place {
        process_group: Some(group),
        process_started: started.as_ref().ok().cloned(),
        ..launch
            .workshop
            .as_ref()
            .map(|workshop| workshop.place.clone())
            .unwrap_or_default()
    })?;
    if let Err(error) = started {
        return Ok(uncertain(format!(
            "its start time could not be read ({error})"
        )));
    }
    let mut logged = logged;
    if let Some(workshop) = &launch.workshop {
        match inside(launch, &mut child, logged.clone(), workshop.wait) {
            Inside::Leads(group, started, after) => {
                report(Place {
                    workshop_group: Some(group),
                    workshop_started: Some(started),
                    ..Place::default()
                })?;
                logged = Ok(after);
            }
            Inside::Ended(status) => {
                return Ok(Became {
                    state: Settled::Failed,
                    reason: Some(format!(
                        "workshop exec ended {} before the Agent ran in the workshop; its log says why",
                        exit(status)
                    )),
                });
            }
            Inside::Unknown(why) => return Ok(uncertain(why)),
        }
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

/// What a launch in a workshop learnt of the Agent's process group inside.
enum Inside {
    /// The group, its start time, and how long the log was after the line naming them.
    Leads(i32, String, u64),
    /// `workshop exec` ended before naming it.
    Ended(ExitStatus),
    Unknown(String),
}

/// Waits for the line naming the Agent's process group inside the workshop, which comes before
/// anything the Agent writes.
fn inside(
    launch: &Launch<'_>,
    child: &mut std::process::Child,
    logged: Result<u64, String>,
    wait: Duration,
) -> Inside {
    let from = match logged {
        Ok(from) => from,
        Err(error) => return Inside::Unknown(format!("its log could not be read ({error})")),
    };
    let path = launch
        .directory
        .join(paths::LOGS)
        .join(log_name(launch.start));
    let deadline = Instant::now() + wait;
    loop {
        // Read before looking whether it ended, so that a line written just before is seen.
        let line = named(&path, from);
        if let Some((group, started, after)) = line {
            return Inside::Leads(group, started, after);
        }
        match child.try_wait() {
            Ok(Some(status)) => return Inside::Ended(status),
            Ok(None) if Instant::now() >= deadline => {
                return Inside::Unknown(format!(
                    "the workshop did not name the Agent's process group within {}",
                    shown_duration(wait)
                ));
            }
            Ok(None) => std::thread::sleep(LOOK),
            Err(error) => {
                return Inside::Unknown(format!("it could not be watched ({error})"));
            }
        }
    }
}

/// The group a log names in a whole line from `from` on, and where that line ends.
fn named(path: &Path, from: u64) -> Option<(i32, String, u64)> {
    let text = std::fs::read(path).ok()?;
    let start = usize::try_from(from).ok()?;
    let mut offset = start;
    for line in text.get(start..)?.split_inclusive(|byte| *byte == b'\n') {
        offset += line.len();
        if !line.ends_with(b"\n") {
            return None;
        }
        if let Some((group, started)) = std::str::from_utf8(line)
            .ok()
            .and_then(crate::workshop::group_line)
        {
            return Some((group, started, u64::try_from(offset).ok()?));
        }
    }
    None
}

/// An Agent that ended at once failed to start if it left nothing in its log; otherwise it ran,
/// and its log says what it did.
fn ended_at_once(launch: &Launch<'_>, logged: Result<u64, String>, status: ExitStatus) -> Became {
    let now = std::fs::metadata(
        launch
            .directory
            .join(paths::LOGS)
            .join(log_name(launch.start)),
    )
    .map(|metadata| metadata.len())
    .map_err(|error| error.to_string());
    match (logged, now) {
        (Ok(before), Ok(after)) if after == before => Became {
            state: Settled::Failed,
            reason: Some(format!(
                "it ended at once {}, and wrote nothing to its log",
                exit(status)
            )),
        },
        (Ok(_), Ok(_)) => Became {
            state: Settled::Started,
            reason: None,
        },
        (Err(error), _) | (_, Err(error)) => uncertain(format!(
            "it ended at once {}, and its log could not be read ({error})",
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

/// A headless Agent's process group, as `stop` ends it.
pub(crate) trait Group {
    fn signal(&self, signal: Signal) -> std::io::Result<()>;
    /// Whether any of its processes still runs.
    fn runs(&self) -> std::io::Result<bool>;
}

/// A process group on this host.
pub(crate) struct HostGroup(pub(crate) i32);

impl Group for HostGroup {
    fn signal(&self, signal: Signal) -> std::io::Result<()> {
        process::signal_group(self.0, signal)
    }

    fn runs(&self) -> std::io::Result<bool> {
        process::group_runs(self.0)
    }
}

/// Ends a process group: SIGTERM, then SIGKILL once `grace` has passed with it still running.
/// Fails, saying why, if it could not be signalled or still runs `killed` after SIGKILL.
pub(crate) fn end(group: &impl Group, grace: Duration, killed: Duration) -> Result<(), String> {
    for (signal, name, wait) in [
        (Signal::TERM, "SIGTERM", grace),
        (Signal::KILL, "SIGKILL", killed),
    ] {
        group
            .signal(signal)
            .map_err(|error| format!("{name} could not be sent ({error})"))?;
        if ended_within(group, wait)? {
            return Ok(());
        }
    }
    Err(format!(
        "it still runs {} after SIGKILL",
        shown_duration(killed)
    ))
}

fn ended_within(group: &impl Group, wait: Duration) -> Result<bool, String> {
    let deadline = Instant::now() + wait;
    loop {
        let runs = group
            .runs()
            .map_err(|error| format!("whether it still runs could not be read ({error})"))?;
        if !runs {
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Ok(false);
        }
        std::thread::sleep(LOOK);
    }
}

fn shown_duration(duration: Duration) -> String {
    format!("{} ms", duration.as_millis())
}

#[cfg(test)]
mod tests {
    use super::{Group, end};
    use rustix::process::Signal;
    use std::{cell::RefCell, io, time::Duration};

    /// A group that refuses signals it is told to, or survives them, recording what it got.
    struct Stand {
        refuses: Option<Signal>,
        survives: bool,
        got: RefCell<Vec<Signal>>,
    }

    impl Group for Stand {
        fn signal(&self, signal: Signal) -> io::Result<()> {
            if self.refuses == Some(signal) {
                return Err(io::Error::from_raw_os_error(1));
            }
            self.got.borrow_mut().push(signal);
            Ok(())
        }

        fn runs(&self) -> io::Result<bool> {
            Ok(self.survives || self.got.borrow().is_empty())
        }
    }

    const SHORT: Duration = Duration::from_millis(30);

    #[test]
    fn a_group_that_survives_sigkill_is_not_ended() {
        let group = Stand {
            refuses: None,
            survives: true,
            got: RefCell::default(),
        };
        assert_eq!(
            end(&group, SHORT, SHORT),
            Err("it still runs 30 ms after SIGKILL".to_owned())
        );
        assert_eq!(*group.got.borrow(), [Signal::TERM, Signal::KILL]);
    }

    #[test]
    fn a_group_that_cannot_be_signalled_is_not_ended() {
        let group = Stand {
            refuses: Some(Signal::TERM),
            survives: false,
            got: RefCell::default(),
        };
        let why = end(&group, SHORT, SHORT).unwrap_err();
        assert!(why.starts_with("SIGTERM could not be sent ("), "{why}");
        assert!(group.got.borrow().is_empty());
    }

    #[test]
    fn a_group_that_ends_on_sigterm_gets_no_sigkill() {
        let group = Stand {
            refuses: None,
            survives: false,
            got: RefCell::default(),
        };
        assert_eq!(end(&group, SHORT, SHORT), Ok(()));
        assert_eq!(*group.got.borrow(), [Signal::TERM]);
    }
}
