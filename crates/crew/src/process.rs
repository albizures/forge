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

/// Field 22 of a stat line. The program's name, field 2, is in brackets and may hold anything, so
/// the fields are counted from its closing bracket.
fn started(stat: &str) -> Option<String> {
    let (_, rest) = stat.rsplit_once(')')?;
    rest.split_whitespace().nth(19).map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::{runs, start_time, started};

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
}
