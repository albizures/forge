//! `forge-broker daemon restart`.
use super::{Caller, Stopped, status};
use crate::{
    build::{UNKNOWN, short},
    clock,
    failure::{Failure, Word},
    limits::Limits,
    paths::printable,
    service::{self, Systemctl},
    wire::status::{DaemonStatus, Status},
};
use std::{
    thread,
    time::{Duration, Instant},
};

/// Pause between looks at which daemon answers.
const LOOK: Duration = Duration::from_millis(50);

/// How long a daemon that is there has to answer, however little time is left.
const ANSWER: Duration = Duration::from_secs(1);

pub(super) fn run(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    service::check_caller("restart", caller.env)?;
    if caller.build.commit == UNKNOWN {
        return Err(Failure::refused(
            "this broker was built without its commit, so it cannot tell its own daemon. \
             Nothing was restarted.",
        )
        .next("install it from a Git checkout.")
        .into());
    }
    let limit = caller.limits.service;
    let deadline = Instant::now() + limit;
    let begun = clock::now()?;
    Systemctl::find(caller.env, limit)?
        .restart()
        .map_err(|failed| failure(format!("{failed}.")))?;
    let daemon = loop {
        let why = match look(caller, deadline)? {
            Ok(daemon) if daemon.build.commit != caller.build.commit => {
                format!("The daemon is {}.", printable(short(&daemon.build.commit)))
            }
            Ok(daemon) if daemon.started <= begun => {
                "The daemon that answers was started before.".to_owned()
            }
            Ok(daemon) => break daemon,
            Err(why) => why,
        };
        let now = Instant::now();
        if now >= deadline {
            return Err(failure(format!(
                "no daemon of commit {} answered within {limit:?} of the restart. {why}",
                caller.build.short_commit()
            ))
            .into());
        }
        thread::sleep(LOOK.min(deadline - now));
    };
    writeln!(caller.stdout, "restarted")?;
    status::print(&daemon, caller)?;
    Ok(())
}

/// Asks once which daemon there is, or says why none can be told.
fn look(caller: &Caller<'_>, deadline: Instant) -> Result<Result<DaemonStatus, String>, Failure> {
    let left = deadline
        .saturating_duration_since(Instant::now())
        .max(ANSWER);
    let client = caller.client_with(Limits {
        unavailable: Duration::ZERO,
        answer: caller.limits.answer.min(left),
        ..caller.limits
    })?;
    Ok(client.call(&Status {}).map_err(|failure| {
        client
            .why_unreachable()
            .filter(|_| failure.word == Word::BrokerUnavailable)
            .map_or(failure.message, str::to_owned)
    }))
}

fn failure(message: String) -> Failure {
    Failure::new(Word::Failed, message).next(service::JOURNAL)
}
