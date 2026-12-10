//! Terminal herdr tab: the CLI opens an unfocused tab, waits until its shell is at its prompt,
//! has herdr run crew's launcher there by its absolute path, and waits until herdr shows an agent
//! of the Kind in the pane. Nothing is typed into the pane but the launcher's path and the launch
//! file's.
use super::{Herdr, INPUT_REFUSED, NewTab, Opened, PROTOCOL, TAB_REFUSED, Unanswered, prompt};
use crate::{
    failure::{Failure, Word},
    headless::Became,
    kind::Kind,
    launcher,
    limits::Limits,
    paths::{self, Env},
    wire::starts::{Place, Settled},
};
use serde_json::{Map, Value};
use std::{
    ffi::OsStr,
    path::{Path, PathBuf},
    time::Instant,
};

/// The herdr and the workspace in it that a tab opens in. A workspace of one herdr means nothing
/// in another.
pub(crate) struct Choice {
    pub(crate) socket: String,
    pub(crate) workspace: String,
}

impl Choice {
    /// The socket from the flag, else `HERDR_SOCKET_PATH`; the workspace from the flag, else
    /// `HERDR_WORKSPACE_ID`, which only names one in the Caller's own herdr.
    pub(crate) fn of(
        socket: Option<&Path>,
        workspace: Option<&str>,
        here: &Path,
        env: &Env,
    ) -> Result<Self, Failure> {
        let variable = |name: &str| env.get(OsStr::new(name)).filter(|value| !value.is_empty());
        let own = variable("HERDR_SOCKET_PATH")
            .map(PathBuf::from)
            .filter(|socket| socket.is_absolute());
        let wanted = socket.map(|socket| here.join(socket));
        let in_own = wanted.is_none() || wanted == own;
        let socket = wanted.or(own).ok_or_else(|| {
            Failure::refused(
                "no herdr is known: HERDR_SOCKET_PATH is not set. Give --herdr-socket and --workspace.",
            )
            .hint("forge-crew start --terminal headless")
        })?;
        let workspace = match workspace {
            Some(workspace) => workspace.to_owned(),
            None => variable("HERDR_WORKSPACE_ID")
                .filter(|_| in_own)
                .and_then(|workspace| workspace.to_str())
                .map(str::to_owned)
                .ok_or_else(|| {
                    Failure::refused(format!(
                        "no workspace of the herdr on {} is known. Give --workspace.",
                        paths::shown(&socket, env)
                    ))
                })?,
        };
        let socket = socket.to_str().map(str::to_owned).ok_or_else(|| {
            Failure::refused(format!(
                "the herdr socket {} is not UTF-8 text.",
                paths::shown(&socket, env)
            ))
        })?;
        Ok(Self { socket, workspace })
    }

    fn herdr(&self) -> Herdr<'_> {
        Herdr {
            socket: Path::new(&self.socket),
        }
    }

    /// Refuses a herdr that does not answer, or speaks a protocol crew was not made for.
    pub(crate) fn check(&self, limits: &Limits) -> Result<(), Failure> {
        match self.herdr().protocol(limits.lookup) {
            Ok(PROTOCOL) => Ok(()),
            Ok(other) => Err(Failure::refused(format!(
                "this herdr speaks protocol {other}, and crew starts Agents in herdr {PROTOCOL} \
                 only. Everything but starting in herdr still works."
            ))
            .hint("forge-crew start --terminal headless")),
            Err(Unanswered::NotSent(error)) => Err(Failure::new(
                Word::HerdrUnavailable,
                format!(
                    "no herdr answers on {} ({error}).",
                    paths::printable(&self.socket)
                ),
            )),
            Err(error) => Err(Failure::new(
                Word::HerdrUnavailable,
                format!(
                    "the herdr on {} does not say which protocol it speaks: {error}.",
                    paths::printable(&self.socket)
                ),
            )),
        }
    }
}

/// What to launch.
pub(crate) struct Launch<'a> {
    pub(crate) choice: &'a Choice,
    pub(crate) kind: Kind,
    pub(crate) label: &'a str,
    pub(crate) working_folder: &'a str,
    pub(crate) launcher: &'a Path,
    pub(crate) file: &'a Path,
    /// What the tab's environment gets: the Agent's variables and those forwarded to it.
    pub(crate) env: Map<String, Value>,
    pub(crate) limits: &'a Limits,
}

/// Launches, reporting the Place handle before anything is typed, and says what became of it. A
/// launch in which herdr was surely never asked to run the launcher deletes the launch file. Fails
/// only when nothing was opened, as the Place could not be reported.
pub(crate) fn launch(
    launch: &Launch<'_>,
    mut report: impl FnMut(Place) -> Result<(), Failure>,
) -> Result<Became, Failure> {
    let deadline = Instant::now() + launch.limits.launch;
    let herdr = launch.choice.herdr();
    let place = Place {
        herdr_socket: Some(launch.choice.socket.clone()),
        herdr_workspace: Some(launch.choice.workspace.clone()),
        ..Place::default()
    };
    if let Err(failure) = report(place) {
        launcher::remove(launch.file);
        return Err(failure);
    }
    let Some(line) = command_line(launch.launcher, launch.file) else {
        launcher::remove(launch.file);
        return Ok(failed(
            "the launcher's path cannot be typed into a pane".to_owned(),
        ));
    };
    let tab = NewTab {
        workspace: &launch.choice.workspace,
        folder: launch.working_folder,
        label: launch.label,
        env: Value::Object(launch.env.clone()),
    };
    let opened = herdr.open_tab(&tab, deadline);
    let opened = match opened {
        Ok(opened) => opened,
        Err(error) => {
            // No pane was had, so nothing can run the launcher.
            launcher::remove(launch.file);
            return Ok(match error {
                Unanswered::NotSent(error) => {
                    failed(format!("herdr could not be asked to open a tab ({error})"))
                }
                error if error.refused_among(&TAB_REFUSED) => {
                    failed(format!("herdr refused to open a tab: {error}"))
                }
                error => uncertain(format!("herdr may have opened a tab: {error}")),
            });
        }
    };
    let watch = Watch {
        herdr,
        opened,
        limits: launch.limits,
    };
    let opened = &watch.opened;
    let place = Place {
        herdr_tab: Some(opened.tab.clone()),
        herdr_pane: Some(opened.pane.clone()),
        ..Place::default()
    };
    if let Err(failure) = report(place) {
        launcher::remove(launch.file);
        let tab = watch.close_if_bare(None);
        return Ok(failed(format!(
            "its tab could not be recorded ({}); {tab}",
            failure.message
        )));
    }
    let Some(shell) = watch.prompt(deadline) else {
        launcher::remove(launch.file);
        let tab = watch.close_if_bare(None);
        return Ok(failed(format!("its shell never was at a prompt; {tab}")));
    };
    match watch.herdr.run(&opened.pane, &line, deadline) {
        Ok(()) => {}
        Err(error @ Unanswered::NotSent(_)) => {
            launcher::remove(launch.file);
            let tab = watch.close_if_bare(Some(shell));
            return Ok(failed(format!(
                "herdr could not be asked to run its launcher: {error}; {tab}"
            )));
        }
        Err(error) if error.refused_among(&INPUT_REFUSED) => {
            launcher::remove(launch.file);
            let tab = watch.close_if_bare(Some(shell));
            return Ok(failed(format!(
                "herdr refused to run its launcher: {error}; {tab}"
            )));
        }
        // The launch file stays: the launcher may yet read it.
        Err(error) => {
            return Ok(uncertain(format!(
                "herdr may have run its launcher: {error}"
            )));
        }
    }
    Ok(watch.agent(launch.kind, deadline))
}

/// A tab that was opened.
struct Watch<'a> {
    herdr: Herdr<'a>,
    opened: Opened,
    limits: &'a Limits,
}

impl Watch<'_> {
    /// Returns the shell once it is at its prompt, seen so twice in a row, or else nothing at the
    /// deadline.
    fn prompt(&self, deadline: Instant) -> Option<u32> {
        let mut before = None;
        loop {
            let limit = deadline.min(Instant::now() + self.limits.lookup);
            let shell = self
                .herdr
                .bare_shell(&self.opened.pane, limit)
                .unwrap_or_else(|error| {
                    tracing::info!(%error, "herdr");
                    None
                })
                .filter(|shell| prompt::edits_a_line(*shell) && prompt::has_no_children(*shell));
            if shell.is_some() && shell == before {
                return shell.filter(|_| Instant::now() < deadline);
            }
            before = shell;
            if Instant::now() + self.limits.poll >= deadline {
                return None;
            }
            std::thread::sleep(self.limits.poll);
        }
    }

    /// Waits until herdr shows an agent of the Kind in the pane: then it started. Otherwise, at
    /// the deadline, crew cannot tell.
    fn agent(&self, kind: Kind, deadline: Instant) -> Became {
        loop {
            let limit = deadline.min(Instant::now() + self.limits.lookup);
            match self.herdr.shows(kind.name(), &self.opened.pane, limit) {
                Ok(true) => {
                    return Became {
                        state: Settled::Started,
                        reason: None,
                    };
                }
                Ok(false) => {}
                Err(error) => tracing::info!(%error, "herdr"),
            }
            if Instant::now() + self.limits.poll >= deadline {
                return uncertain(format!(
                    "herdr ran its launcher, but showed no {} agent in its pane in time",
                    kind.name()
                ));
            }
            std::thread::sleep(self.limits.poll);
        }
    }

    /// Closes the tab if it holds no more than the shell that was opened in it, with nothing
    /// under it: the shell seen at its prompt, if one was. Says what became of the tab.
    fn close_if_bare(&self, seen: Option<u32>) -> &'static str {
        let deadline = Instant::now() + self.limits.lookup;
        let bare = || -> Result<bool, Unanswered> {
            if !self.herdr.is_alone(&self.opened, deadline)? {
                return Ok(false);
            }
            let shell = self.herdr.bare_shell(&self.opened.pane, deadline)?;
            Ok(shell.is_some_and(|shell| {
                seen.is_none_or(|seen| seen == shell) && prompt::has_no_children(shell)
            }))
        };
        match bare() {
            Ok(true) => {}
            Ok(false) => return "its tab was left open",
            Err(error) => {
                tracing::info!(%error, "herdr");
                return "its tab was left open";
            }
        }
        match self.herdr.close_tab(&self.opened.tab, deadline) {
            Ok(()) => "its bare tab was closed",
            Err(error) => {
                tracing::info!(%error, "herdr");
                "its tab may still be open"
            }
        }
    }
}

/// The line typed into the pane: the launcher and the launch file, each quoted for the shell. A
/// path with a control character in it is not typed.
fn command_line(launcher: &Path, file: &Path) -> Option<String> {
    let quoted = |path: &Path| {
        let text = path.to_str()?;
        (!text.chars().any(char::is_control)).then(|| format!("'{}'", text.replace('\'', r"'\''")))
    };
    Some(format!("{} {}", quoted(launcher)?, quoted(file)?))
}

fn failed(reason: String) -> Became {
    Became {
        state: Settled::Failed,
        reason: Some(reason),
    }
}

fn uncertain(reason: String) -> Became {
    Became {
        state: Settled::Uncertain,
        reason: Some(reason),
    }
}
