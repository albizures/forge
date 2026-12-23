//! Fake `claude` and `pi` programs on the Caller's `PATH`. Each records its arguments, environment,
//! working folder and process id under the Start it was given (`FORGE_CREW_START`), and then does
//! what its cue (`FAKE_KIND_CUE`) says:
//!
//! - `stay` (the default): stays alive, as an Agent at work;
//! - `exit:<n>`: exits at once with status `n`, writing nothing;
//! - `say-exit:<n>`: writes a line to standard output, then exits with status `n`;
//! - `say-stay`: writes a line to standard output, then stays alive;
//! - `ignore-term`: stays alive, ignoring SIGTERM;
//! - `late-stay`: stays alive, but becomes the process known as a fake only after `start`
//!   has returned. A test must ask for its record, or the World may be dropped before it knows it.
//!
//! When the World is dropped it ends every recorded fake that is then [`alive`](Record::alive) and
//! leads its process group, with that group. So it does not end a `late-stay` that has yet to
//! become the process known as a fake, nor a fake in a herdr tab, which leads no group: the fake
//! herdr ends that one, when the tab is closed or the fake herdr is dropped.

use std::{
    collections::BTreeMap,
    ffi::OsString,
    fs,
    os::unix::{ffi::OsStringExt, fs::PermissionsExt},
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

/// How long a fake that stays alive lives at most, so that nothing outlives a test run for long.
/// Also how the World knows a process for one of its fakes.
pub const STAY: &str = "3599";

/// The Kinds crew starts.
pub const KINDS: [&str; 2] = ["claude", "pi"];

/// Writes the fake Kinds into `bin`, recording into `records`.
pub fn install(bin: &Path) {
    let script = format!(
        r#"#!/bin/sh
record="$FAKE_KIND_RECORDS/${{FORGE_CREW_START:-none}}"
printf '%s' "${{0##*/}}" > "$record.kind"
printf '%s\0' "$@" > "$record.args"
{env} -0 > "$record.env"
pwd > "$record.cwd"
printf '%s\n' "$$" > "$record.pid"
cue="${{FAKE_KIND_CUE:-stay}}"
case "$cue" in
  stay) exec {sleep} {STAY} ;;
  say-stay) echo "the fake ${{0##*/}} is at work"; exec {sleep} {STAY} ;;
  ignore-term) trap '' TERM; exec {sleep} {STAY} ;;
  late-stay) {sleep} 1; exec {sleep} {STAY} ;;
  exit:*) exit "${{cue#exit:}}" ;;
  say-exit:*) echo "the fake ${{0##*/}} says hello"; exit "${{cue#say-exit:}}" ;;
esac
exit 99
"#,
        env = system_program("env").display(),
        sleep = system_program("sleep").display(),
    );
    for kind in KINDS {
        let path = bin.join(kind);
        fs::write(&path, &script).unwrap();
        fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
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

/// The longest a test waits for a fake to do what it was cued to, or to end once it was killed.
pub const WAIT: Duration = Duration::from_secs(30);

/// What a fake Kind recorded about itself.
#[derive(Debug)]
pub struct Record {
    pub kind: String,
    pub args: Vec<String>,
    pub env: BTreeMap<String, String>,
    pub cwd: PathBuf,
    pub pid: i32,
}

impl Record {
    /// Waits until the fake started for this Start has recorded itself and, unless it was cued to
    /// exit, is [`alive`](Self::alive). Fails once `limit` has passed.
    #[track_caller]
    pub fn wait(records: &Path, start: &str, limit: Duration) -> Self {
        let base = records.join(start);
        let file = |suffix: &str| base.with_extension(suffix);
        let deadline = Instant::now() + limit;
        let pid = loop {
            if let Ok(text) = fs::read_to_string(file("pid"))
                && let Some(pid) = text.strip_suffix('\n')
            {
                break pid.parse().unwrap();
            }
            assert!(Instant::now() < deadline, "no fake Kind ran for {start}");
            std::thread::sleep(Duration::from_millis(20));
        };
        let split = |bytes: Vec<u8>| -> Vec<String> {
            let mut parts: Vec<String> = bytes
                .split(|byte| *byte == 0)
                .map(|part| String::from_utf8(part.to_vec()).unwrap())
                .collect();
            // Every part ends with a NUL, so the last split is empty.
            assert_eq!(parts.pop().as_deref(), Some(""));
            parts
        };
        let env = split(fs::read(file("env")).unwrap())
            .into_iter()
            .map(|pair| {
                let (name, value) = pair.split_once('=').unwrap();
                (name.to_owned(), value.to_owned())
            })
            .collect();
        let cwd = fs::read(file("cwd")).unwrap();
        let record = Self {
            kind: fs::read_to_string(file("kind")).unwrap(),
            args: split(fs::read(file("args")).unwrap()),
            env,
            cwd: PathBuf::from(OsString::from_vec(
                cwd.strip_suffix(b"\n").unwrap().to_vec(),
            )),
            pid,
        };
        // It records itself before it becomes the process that `alive` knows.
        while record.stays() && !record.alive() {
            assert!(
                Instant::now() < deadline,
                "the fake Kind for {start} (process {pid}) recorded itself, but was not seen alive"
            );
            std::thread::sleep(Duration::from_millis(1));
        }
        record
    }

    /// Whether its cue has it stay alive.
    fn stays(&self) -> bool {
        self.env
            .get("FAKE_KIND_CUE")
            .is_none_or(|cue| !cue.starts_with("exit:") && !cue.starts_with("say-exit:"))
    }

    /// Whether the fake's process runs as the long `sleep` that a fake which stays alive becomes.
    /// False for one that still runs its script before that, although its process runs, and for a
    /// zombie.
    pub fn alive(&self) -> bool {
        is_fake(self.pid)
    }

    /// The fake's process group and session, as Linux shows them.
    pub fn group_and_session(&self) -> (i32, i32) {
        let stat = fs::read_to_string(format!("/proc/{}/stat", self.pid)).unwrap();
        let (_, rest) = stat.rsplit_once(')').unwrap();
        let fields: Vec<&str> = rest.split_whitespace().collect();
        (fields[2].parse().unwrap(), fields[3].parse().unwrap())
    }

    /// Whether the fake's process still runs, whatever its program: false only once forge-crew too
    /// sees it as ended.
    pub fn runs(&self) -> bool {
        runs(self.pid)
    }

    /// Ends the fake's process group, as a test's own stand-in for a Stop, and returns once the
    /// fake no longer [`runs`](Self::runs). Waiting until it is not [`alive`](Self::alive) would
    /// be too short: a dying process loses its command line before it has ended.
    #[track_caller]
    pub fn end(&self) {
        let pid = rustix::process::Pid::from_raw(self.pid).unwrap();
        rustix::process::kill_process_group(pid, rustix::process::Signal::KILL).unwrap();
        let deadline = Instant::now() + WAIT;
        while self.runs() {
            assert!(
                Instant::now() < deadline,
                "the fake {} (process {pid}) was killed, but has not ended",
                self.kind
            );
            std::thread::sleep(Duration::from_millis(1));
        }
    }
}

/// Whether this process still runs. A zombie does not.
fn runs(pid: i32) -> bool {
    fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|stat| {
        let (_, rest) = stat.rsplit_once(')').unwrap();
        !matches!(rest.split_whitespace().next(), Some("Z" | "X"))
    })
}

/// Whether this process is a fake that stays alive and has become its long `sleep`.
pub fn is_fake(pid: i32) -> bool {
    let cmdline = fs::read(format!("/proc/{pid}/cmdline")).unwrap_or_default();
    runs(pid) && cmdline.ends_with(format!("\0{STAY}\0").as_bytes())
}

/// Ends every fake recorded here that [`is_fake`] knows and that leads its process group, with that
/// group.
pub fn end_all(records: &Path) {
    let Ok(entries) = fs::read_dir(records) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().is_some_and(|extension| extension == "pid")
            && let Ok(text) = fs::read_to_string(&path)
            && let Ok(pid) = text.trim().parse::<i32>()
            && is_fake(pid)
            && let Some(pid) = rustix::process::Pid::from_raw(pid)
        {
            // It may have ended since.
            let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
        }
    }
}
