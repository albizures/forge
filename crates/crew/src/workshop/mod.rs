//! Isolation Workshop: a workshop the Operator made, which crew starts Agents in and never
//! creates, changes or removes. crew runs only `workshop info`, `workshop connections` and
//! `workshop exec`, and reads the workshop's definition from the host.
//!
//! The Agent sees its working folder and account folder at their host paths (Path Parity): the
//! workshop's project is the folder holding its definition, `.workshop/<name>.yaml`, found by
//! walking up from the working folder.
pub(crate) mod checks;

use crate::{
    headless::Group,
    kind::Kind,
    paths::{Env, printable},
};
use rustix::process::Signal;
use std::{
    ffi::{OsStr, OsString},
    io::{self, Read},
    os::unix::{fs::PermissionsExt, process::ExitStatusExt},
    path::{Path, PathBuf},
    process::{Command, ExitStatus, Stdio},
    time::{Duration, Instant},
};

/// The program crew runs.
pub(crate) const PROGRAM: &str = "workshop";

/// How often crew looks whether a workshop command has finished.
const LOOK: Duration = Duration::from_millis(10);

/// Where an Agent runs: on the host, or in a workshop.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Isolation {
    None,
    Workshop(String),
}

impl std::str::FromStr for Isolation {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        if text == "none" {
            return Ok(Self::None);
        }
        let Some(name) = text.strip_prefix("workshop:") else {
            return Err("an Isolation is none or workshop:<name>".to_owned());
        };
        if is_name(name) {
            Ok(Self::Workshop(name.to_owned()))
        } else {
            Err(format!(
                "{} is no workshop name: 1 to 63 lowercase letters, digits and dashes, starting \
                 with a letter",
                printable(name)
            ))
        }
    }
}

fn is_name(name: &str) -> bool {
    (1..=63).contains(&name.len())
        && name.starts_with(|first: char| first.is_ascii_lowercase())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// The first line a launch in a workshop writes to the Start's log, before anything else runs
/// there, followed by the group and its start time.
pub(crate) const GROUP_LINE: &str = "forge-crew: in the workshop, the Agent leads process group ";

/// Run inside by `setsid -w`, so that it leads a new session and process group: names that group
/// and its start time on the first line, then becomes the Kind with its arguments.
const LEAD: &str = r#"printf '%s%s %s\n' "$0" "$$" "$(cut -d' ' -f22 /proc/$$/stat)"; exec "$@""#;

/// Says, inside, which folders given are missing, by their place among them, and where the Kind
/// is on `PATH`.
const LOOK_INSIDE: &str = r#"kind=$1; shift
place=0
for folder; do place=$((place + 1)); [ -d "$folder" ] || echo "missing $place"; done
found=$(command -v "$kind") && printf 'kind %s\n' "$found"
echo checked"#;

/// Says, inside, whether the process that started at `$2` still runs as `$1`.
const OBSERVE: &str = r#"stat=$(cat "/proc/$1/stat" 2>/dev/null) || { echo gone; exit 0; }
started=$2
set -- ${stat##*) }
case $1 in Z|X) echo gone; exit 0 ;; esac
if [ "${20}" = "$started" ]; then echo runs; else echo gone; fi"#;

/// Sends, inside, signal `$1` to process group `$2`, and says whether any of its processes still
/// runs. A group with no process left has had it.
const SIGNAL: &str = r#"signal=$1 group=$2
[ "$signal" = none ] || kill -s "$signal" -- "-$group" 2>/dev/null
for file in /proc/[0-9]*/stat; do
  stat=$(cat "$file" 2>/dev/null) || continue
  set -- ${stat##*) }
  if [ "$3" = "$group" ] && [ "$1" != Z ] && [ "$1" != X ]; then echo runs; exit 0; fi
done
echo gone"#;

/// A workshop crew runs commands against.
#[derive(Clone, Debug)]
pub(crate) struct Workshop {
    /// The `workshop` program.
    pub(crate) program: PathBuf,
    pub(crate) name: String,
    /// The folder holding its definition.
    pub(crate) project: PathBuf,
    /// The environment its commands get, or none for this process's own.
    pub(crate) env: Option<Env>,
    /// How long one of its commands may take.
    pub(crate) wait: Duration,
}

/// What a workshop command did.
pub(crate) struct Answered {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: String,
    pub(crate) stderr: String,
}

impl Answered {
    /// Its first line on standard error, or its exit status, for a reason.
    pub(crate) fn why(&self) -> String {
        let said = self.stderr.lines().find(|line| !line.trim().is_empty());
        said.map_or_else(|| exit(self.status), |line| printable(line.trim()))
    }
}

impl Workshop {
    /// `workshop <args>`, run in the project, with nothing on its input.
    fn command(&self, args: &[&OsStr]) -> Command {
        let mut command = Command::new(&self.program);
        command
            .args(args)
            .current_dir(&self.project)
            .stdin(Stdio::null());
        if let Some(env) = &self.env {
            command.env_clear().envs(env);
        }
        command
    }

    /// Runs a command and collects what it says, within [`Workshop::wait`].
    fn ask(&self, args: &[&OsStr]) -> Result<Answered, String> {
        let shown = args
            .first()
            .map_or_else(String::new, |first| first.to_string_lossy().into_owned());
        let mut child = self
            .command(args)
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .map_err(|error| {
                format!(
                    "{} could not be run ({error})",
                    printable(&self.program.to_string_lossy())
                )
            })?;
        let reader = |pipe: Option<Box<dyn Read + Send>>| {
            std::thread::spawn(move || {
                let mut text = Vec::new();
                if let Some(mut pipe) = pipe {
                    // What was read before an error is kept.
                    let _ = pipe.read_to_end(&mut text);
                }
                String::from_utf8_lossy(&text).into_owned()
            })
        };
        let stdout = reader(child.stdout.take().map(|pipe| Box::new(pipe) as _));
        let stderr = reader(child.stderr.take().map(|pipe| Box::new(pipe) as _));
        let deadline = Instant::now() + self.wait;
        let status = loop {
            match child.try_wait() {
                Ok(Some(status)) => break status,
                Ok(None) if Instant::now() >= deadline => {
                    // Ending it is all that is left to do; it may have just ended.
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(format!(
                        "workshop {shown} did not answer within {} ms",
                        self.wait.as_millis()
                    ));
                }
                Ok(None) => std::thread::sleep(LOOK),
                Err(error) => {
                    return Err(format!("workshop {shown} could not be watched ({error})"));
                }
            }
        };
        let joined = |reader: std::thread::JoinHandle<String>| reader.join().unwrap_or_default();
        Ok(Answered {
            status,
            stdout: joined(stdout),
            stderr: joined(stderr),
        })
    }

    /// `workshop info <name>`.
    pub(crate) fn info(&self) -> Result<Answered, String> {
        self.ask(&[OsStr::new("info"), OsStr::new(&self.name)])
    }

    /// `workshop list`, only to tell whether workshops can be listed at all.
    pub(crate) fn list(&self) -> Result<Answered, String> {
        self.ask(&[OsStr::new("list")])
    }

    /// `workshop connections <name>`.
    pub(crate) fn connections(&self) -> Result<Answered, String> {
        self.ask(&[OsStr::new("connections"), OsStr::new(&self.name)])
    }

    /// `workshop exec -p <project> [-w <folder>] [--env NAME]… <name> -- <command>`. Variables go
    /// by name only, inherited from crew's process, so that no value is in any command line.
    pub(crate) fn exec_args(
        &self,
        folder: Option<&Path>,
        forward: &[String],
        command: &[&OsStr],
    ) -> Vec<OsString> {
        let mut args: Vec<OsString> = vec!["exec".into(), "-p".into(), self.project.clone().into()];
        if let Some(folder) = folder {
            args.extend(["-w".into(), folder.as_os_str().to_owned()]);
        }
        for name in forward {
            args.extend(["--env".into(), name.into()]);
        }
        args.extend([self.name.clone().into(), "--".into()]);
        args.extend(command.iter().map(|part| (*part).to_owned()));
        args
    }

    /// Runs a shell script inside and gives its answer.
    fn script(&self, script: &str, args: &[&OsStr]) -> Result<Answered, String> {
        let command: Vec<&OsStr> = [OsStr::new("sh"), OsStr::new("-c"), OsStr::new(script)]
            .into_iter()
            .chain([OsStr::new("sh")])
            .chain(args.iter().copied())
            .collect();
        let args = self.exec_args(None, &[], &command);
        let args: Vec<&OsStr> = args.iter().map(OsString::as_os_str).collect();
        self.ask(&args)
    }

    /// A script's one word of answer, which must be one of these.
    fn word(&self, script: &str, args: &[&OsStr], words: &[&str]) -> Result<String, String> {
        let answered = self.script(script, args)?;
        let said = answered.stdout.trim();
        if answered.status.success() && words.contains(&said) {
            Ok(said.to_owned())
        } else {
            Err(format!("workshop exec did not say ({})", answered.why()))
        }
    }

    /// Which of these folders are missing inside, and where the Kind is on `PATH` there.
    pub(crate) fn look_inside(&self, kind: Kind, folders: &[&Path]) -> Result<Inside, String> {
        let args: Vec<&OsStr> = std::iter::once(OsStr::new(kind.name()))
            .chain(folders.iter().map(|folder| folder.as_os_str()))
            .collect();
        let answered = self.script(LOOK_INSIDE, &args)?;
        if !answered.status.success() || answered.stdout.lines().last() != Some("checked") {
            return Err(format!("workshop exec did not say ({})", answered.why()));
        }
        let mut missing = Vec::new();
        let mut found = None;
        for line in answered.stdout.lines() {
            if let Some(place) = line.strip_prefix("missing ") {
                let folder = place
                    .parse::<usize>()
                    .ok()
                    .and_then(|place| folders.get(place.checked_sub(1)?))
                    .ok_or_else(|| format!("workshop exec said {}", printable(line)))?;
                missing.push(folder.to_path_buf());
            } else if let Some(path) = line.strip_prefix("kind ") {
                found = Some(path.to_owned());
            }
        }
        Ok(Inside {
            missing,
            kind: found,
        })
    }

    /// The command that runs the Kind inside, leading its own process group, which the first
    /// line it writes names.
    pub(crate) fn launch_command(kind: Kind, arguments: &[String]) -> Vec<OsString> {
        ["setsid", "-w", "sh", "-c", LEAD, GROUP_LINE, kind.name()]
            .into_iter()
            .map(OsString::from)
            .chain(arguments.iter().map(OsString::from))
            .collect()
    }

    /// Whether the process that started at `started` still runs as `group` inside; an error when
    /// the workshop does not say.
    pub(crate) fn runs(&self, group: i32, started: &str) -> Result<bool, String> {
        let group = group.to_string();
        self.word(
            OBSERVE,
            &[OsStr::new(&group), OsStr::new(started)],
            &["runs", "gone"],
        )
        .map(|word| word == "runs")
    }
}

/// An Agent's process group inside a workshop, signalled through `workshop exec`.
pub(crate) struct WorkshopGroup<'a> {
    pub(crate) workshop: &'a Workshop,
    pub(crate) group: i32,
}

impl WorkshopGroup<'_> {
    fn ask(&self, signal: &str) -> io::Result<bool> {
        let group = self.group.to_string();
        self.workshop
            .word(
                SIGNAL,
                &[OsStr::new(signal), OsStr::new(&group)],
                &["runs", "gone"],
            )
            .map(|word| word == "runs")
            .map_err(io::Error::other)
    }
}

impl Group for WorkshopGroup<'_> {
    fn signal(&self, signal: Signal) -> io::Result<()> {
        let name = match signal {
            Signal::TERM => "TERM",
            Signal::KILL => "KILL",
            _ => return Err(io::Error::other("crew sends only SIGTERM and SIGKILL")),
        };
        self.ask(name).map(drop)
    }

    fn runs(&self) -> io::Result<bool> {
        self.ask("none")
    }
}

/// The group and start time a launch's group line names.
pub(crate) fn group_line(line: &str) -> Option<(i32, String)> {
    let (group, started) = line.strip_prefix(GROUP_LINE)?.trim_end().split_once(' ')?;
    let group = group.parse().ok().filter(|group: &i32| *group > 1)?;
    (!started.is_empty() && started.bytes().all(|byte| byte.is_ascii_digit()))
        .then(|| (group, started.to_owned()))
}

/// Finds the `workshop` program on a `PATH`.
pub(crate) fn find(path: Option<&OsStr>) -> Option<PathBuf> {
    std::env::split_paths(path?)
        .filter(|directory| directory.is_absolute())
        .map(|directory| directory.join(PROGRAM))
        .find(|candidate| {
            std::fs::metadata(candidate).is_ok_and(|metadata| {
                metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
            })
        })
}

/// The project of a workshop: the nearest folder at or above `folder` holding its definition.
pub(crate) fn project(folder: &Path, name: &str) -> Option<PathBuf> {
    folder
        .ancestors()
        .find(|above| definition(above, name).is_file())
        .map(Path::to_owned)
}

/// Where a workshop's definition is in its project.
pub(crate) fn definition(project: &Path, name: &str) -> PathBuf {
    project.join(".workshop").join(format!("{name}.yaml"))
}

fn exit(status: ExitStatus) -> String {
    match (status.code(), status.signal()) {
        (Some(code), _) => format!("exit status {code}"),
        (None, Some(signal)) => format!("signal {signal}"),
        (None, None) => status.to_string(),
    }
}

/// What [`Workshop::look_inside`] found.
pub(crate) struct Inside {
    /// The folders asked about that are missing inside, in the order asked.
    pub(crate) missing: Vec<PathBuf>,
    /// Where the Kind is on `PATH` inside, if it is.
    pub(crate) kind: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::{GROUP_LINE, Isolation, group_line};

    #[test]
    fn an_isolation_is_none_or_a_named_workshop() {
        assert_eq!("none".parse(), Ok(Isolation::None));
        assert_eq!(
            "workshop:dev-1".parse(),
            Ok(Isolation::Workshop("dev-1".into()))
        );
        for bad in [
            "workshop:",
            "workshop:-x",
            "workshop:a/b",
            "workshop:Dev",
            "sbx:x",
            "workshop",
        ] {
            assert!(bad.parse::<Isolation>().is_err(), "{bad}");
        }
    }

    #[test]
    fn a_group_line_names_the_group_and_its_start_time() {
        assert_eq!(
            group_line(&format!("{GROUP_LINE}4242 98765\n")),
            Some((4242, "98765".to_owned()))
        );
        for bad in ["4242", "x 1", "1 1", "4242 ", "4242 a"] {
            assert_eq!(group_line(&format!("{GROUP_LINE}{bad}")), None, "{bad}");
        }
        assert_eq!(group_line("4242 98765"), None);
    }
}
