//! What Linux says about a process, so that a process group recorded at a Start is told apart from
//! a later one that reuses its number.
use std::{fs, io};

/// When the process started, in clock ticks since the machine booted, as `/proc/<pid>/stat` gives
/// it. Never changes for a process, even when it `exec`s another program.
pub(crate) fn start_time(pid: i32) -> io::Result<String> {
    let stat = fs::read_to_string(format!("/proc/{pid}/stat"))?;
    started(&stat).ok_or_else(|| io::Error::other(format!("/proc/{pid}/stat has no start time")))
}

/// Whether the process that started at `started` still runs as `pid`: the same process, not a
/// later one that reuses its number, and not a zombie waiting to be reaped.
pub(crate) fn runs(pid: i32, started: &str) -> bool {
    let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    let zombie = stat
        .rsplit_once(')')
        .is_some_and(|(_, rest)| matches!(rest.split_whitespace().next(), Some("Z" | "X")));
    !zombie && self::started(&stat).as_deref() == Some(started)
}

/// Whether any process of the group still runs; zombies waiting to be reaped do not.
pub(crate) fn group_runs(group: i32) -> io::Result<bool> {
    for entry in fs::read_dir("/proc")? {
        let name = entry?.file_name();
        let Some(pid) = name.to_str().and_then(|name| name.parse::<i32>().ok()) else {
            continue;
        };
        // A process that ended since the listing has no stat.
        let Ok(stat) = fs::read_to_string(format!("/proc/{pid}/stat")) else {
            continue;
        };
        if let Some((_, rest)) = stat.rsplit_once(')') {
            let mut fields = rest.split_whitespace();
            let state = fields.next();
            let in_group = fields.nth(1).and_then(|field| field.parse().ok()) == Some(group);
            if in_group && !matches!(state, Some("Z" | "X")) {
                return Ok(true);
            }
        }
    }
    Ok(false)
}

/// Sends a signal to every process of the group. A group with no process left has had it.
pub(crate) fn signal_group(group: i32, signal: rustix::process::Signal) -> io::Result<()> {
    let pid = rustix::process::Pid::from_raw(group)
        .ok_or_else(|| io::Error::other(format!("{group} is no process group")))?;
    match rustix::process::kill_process_group(pid, signal) {
        Err(rustix::io::Errno::SRCH) => Ok(()),
        done => done.map_err(io::Error::from),
    }
}

/// Field 22 of a stat line. The program's name, field 2, is in brackets and may hold anything, so
/// the fields are counted from its closing bracket.
fn started(stat: &str) -> Option<String> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(19).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::{group_runs, runs, signal_group, start_time, started};
    use std::os::unix::process::CommandExt;

    #[test]
    fn the_start_time_is_found_whatever_the_program_is_called() {
        let fields: Vec<String> = (3..=30).map(|field| field.to_string()).collect();
        let stat = format!("4242 (a) b (c)) {}\n", fields.join(" "));
        assert_eq!(started(&stat).as_deref(), Some("22"));
        assert_eq!(started("4242 (a) S 1"), None);
    }

    #[test]
    fn this_process_has_one_that_stays() {
        let pid = i32::try_from(std::process::id()).unwrap();
        let first = start_time(pid).unwrap();
        assert!(first.parse::<u64>().is_ok(), "{first}");
        assert_eq!(start_time(pid).unwrap(), first);
        assert!(runs(pid, &first));
        assert!(!runs(pid, "0"));
    }

    #[test]
    fn a_reaped_process_no_longer_runs() {
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let pid = i32::try_from(child.id()).unwrap();
        let started = start_time(pid).unwrap();
        child.wait().unwrap();
        assert!(!runs(pid, &started));
    }

    #[test]
    fn a_group_runs_until_its_last_process_has_gone() {
        let mut child = std::process::Command::new("sleep")
            .arg("30")
            .process_group(0)
            .spawn()
            .unwrap();
        let group = i32::try_from(child.id()).unwrap();
        assert!(group_runs(group).unwrap());
        signal_group(group, rustix::process::Signal::KILL).unwrap();
        child.wait().unwrap();
        assert!(!group_runs(group).unwrap());
        // A group with no process left has had every signal.
        signal_group(group, rustix::process::Signal::TERM).unwrap();
    }
}
