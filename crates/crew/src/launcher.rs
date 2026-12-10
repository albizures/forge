//! Crew's launcher: crew's own binary, run through a link named after the Kind (ADR-0002). Every
//! Start goes through it, so that a Place runs one known program, with no prompt or flag in its
//! command line. It reads the launch file the CLI wrote, deletes it before running anything, and
//! `exec`s the real Kind.
use crate::{
    failure::{Failure, Word},
    ids,
    kind::{Kind, Terminal},
    paths::{self, Env},
};
use serde::{Deserialize, Serialize};
use std::{
    ffi::{OsStr, OsString},
    fs::{self, DirBuilder, OpenOptions},
    io::{ErrorKind, Write},
    os::unix::{
        fs::{DirBuilderExt, OpenOptionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::Command,
};

/// What the launcher is to run. It never holds the token: that is in the launcher's environment.
#[derive(Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct LaunchFile {
    pub(crate) kind: Kind,
    pub(crate) terminal: Terminal,
    pub(crate) working_folder: PathBuf,
    pub(crate) native_flags: Vec<String>,
    pub(crate) prompt: String,
}

impl LaunchFile {
    /// Writes it owner-only into the directory's launch files, and returns its path.
    pub(crate) fn write(&self, directory: &Path, start: &str) -> Result<PathBuf, Failure> {
        let launches = owner_only_directory(&directory.join(paths::LAUNCHES))?;
        let path = launches.join(format!("{start}-{}.json", ids::uuid()?));
        let text = serde_json::to_vec(self)
            .map_err(|error| Failure::new(Word::Unknown, error.to_string()))?;
        let written = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&path)
            .and_then(|mut file| file.write_all(&text));
        if let Err(error) = written {
            remove(&path);
            return Err(cannot_launch(&format!("write its launch file ({error})")));
        }
        Ok(path)
    }

    /// Reads a launch file and deletes it.
    fn take(path: &Path) -> Result<Self, Failure> {
        let text = fs::read(path);
        // Deleted even when it cannot be read, so that nothing of it stays.
        remove(path);
        let text = text.map_err(|error| {
            Failure::refused(format!("the launch file cannot be read ({error})."))
        })?;
        serde_json::from_slice(&text)
            .map_err(|error| Failure::refused(format!("the launch file is not one ({error}).")))
    }
}

/// Deletes a launch file, if it is still there.
pub(crate) fn remove(path: &Path) {
    if let Err(error) = fs::remove_file(path)
        && error.kind() != ErrorKind::NotFound
    {
        // The launch goes on; the file holds no token.
        tracing::warn!(%error, "a launch file could not be deleted");
    }
}

/// The launcher of a Kind in crew's directory, made or remade as a link to this binary.
pub(crate) fn link(directory: &Path, kind: Kind) -> Result<PathBuf, Failure> {
    let launchers = owner_only_directory(&directory.join(paths::LAUNCHERS))?;
    let own = std::env::current_exe()
        .map_err(|error| cannot_launch(&format!("find its own program ({error})")))?;
    let link = launchers.join(kind.name());
    if fs::read_link(&link).is_ok_and(|target| target == own) {
        return Ok(link);
    }
    // Made beside it and moved over it, so that a launcher is always whole.
    let new = launchers.join(format!(".{}-{}", kind.name(), ids::uuid()?));
    std::os::unix::fs::symlink(&own, &new)
        .and_then(|()| fs::rename(&new, &link))
        .map_err(|error| {
            remove(&new);
            cannot_launch(&format!("make its launcher {} ({error})", link.display()))
        })?;
    Ok(link)
}

fn owner_only_directory(path: &Path) -> Result<PathBuf, Failure> {
    match DirBuilder::new().mode(0o700).create(path) {
        Err(error) if error.kind() != ErrorKind::AlreadyExists => {
            Err(cannot_launch(&format!("make {} ({error})", path.display())))
        }
        _ => Ok(path.to_owned()),
    }
}

fn cannot_launch(what: &str) -> Failure {
    Failure::refused(format!("crew could not {what}, so nothing was started."))
}

/// The Kind whose launcher this program was run as, from the name it was run by.
pub(crate) fn kind_of(program: &OsStr) -> Option<Kind> {
    Path::new(program)
        .file_name()
        .and_then(OsStr::to_str)
        .and_then(Kind::named)
}

/// Runs as the launcher of a Kind: returns only if the Kind could not be run.
pub(crate) fn run(kind: Kind, args: &[OsString], env: &Env) -> Failure {
    let [launch_file] = args else {
        return Failure::new(
            Word::Usage,
            format!(
                "this is crew's launcher for {}, which takes a launch file and nothing else.",
                kind.name()
            ),
        );
    };
    let launch = match LaunchFile::take(Path::new(launch_file)) {
        Ok(launch) => launch,
        Err(failure) => return failure,
    };
    if launch.kind != kind {
        return Failure::refused(format!(
            "the launch file is for {}, not {}.",
            launch.kind.name(),
            kind.name()
        ));
    }
    // A headless Agent leads its own session and process group, away from the Caller's terminal.
    if launch.terminal == Terminal::Headless
        && let Err(error) = rustix::process::setsid()
    {
        return Failure::refused(format!(
            "the launcher could not leave the Caller's session ({error})."
        ));
    }
    let Some(program) = kind.find(env.get(OsStr::new("PATH")).map(OsString::as_os_str)) else {
        return kind_missing(kind);
    };
    let error = Command::new(program)
        .args(kind.arguments(launch.terminal, &launch.native_flags, &launch.prompt))
        .current_dir(&launch.working_folder)
        .env_clear()
        .envs(env)
        .env("PWD", &launch.working_folder)
        .exec();
    Failure::refused(format!("{} could not be run ({error}).", kind.name()))
}

/// The Kind's program is not on `PATH`.
pub(crate) fn kind_missing(kind: Kind) -> Failure {
    Failure::new(
        Word::KindMissing,
        format!(
            "{} is not on PATH, so no {} Agent can be started.",
            kind.name(),
            kind.name()
        ),
    )
}

#[cfg(test)]
mod tests {
    use super::LaunchFile;
    use crate::kind::{Kind, Terminal};

    /// What a launch file can hold, so that no token can be put in it.
    #[test]
    fn a_launch_file_holds_what_to_run_and_nothing_else() {
        let launch = LaunchFile {
            kind: Kind::Claude,
            terminal: Terminal::Headless,
            working_folder: "/work".into(),
            native_flags: vec!["--model".into(), "sonnet".into()],
            prompt: "line\\nline".into(),
        };
        let json = serde_json::to_value(&launch).unwrap();
        let mut keys: Vec<&str> = json
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .collect();
        keys.sort_unstable();
        assert_eq!(
            keys,
            [
                "kind",
                "native_flags",
                "prompt",
                "terminal",
                "working_folder"
            ]
        );
        let token = serde_json::json!({
            "kind": "claude", "terminal": "headless", "working_folder": "/work",
            "native_flags": [], "prompt": "", "token": "v4.public.x"
        });
        assert!(serde_json::from_value::<LaunchFile>(token).is_err());
    }
}
