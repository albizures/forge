//! Reserving Starts, recording their launch, and reading them back.
use super::{
    Shared,
    observe::{observe, observe_all},
};
use crate::{
    clock,
    failure::{Failure, Word},
    ids::{self, StartId},
    kind::Terminal,
    label, paths,
    store::Selector,
    wire::starts::{
        Asking, Caller, List, Listed, LogPiece, Logs, ReportPlace, Reserve, Reserved, Settle, Show,
        Shown, Start, State, StopHandle, Stopped,
    },
};
use std::{
    fs::File,
    io::{ErrorKind, Read, Seek, SeekFrom},
};

/// The most of a log one answer carries.
const LOG_PIECE: u64 = 64 * 1024;

/// Reserves a Start. The Starts that hold its Label or its `--as` Principal are observed first,
/// so that one whose Agent has gone holds neither.
pub(super) fn reserve(shared: &Shared, request: &Reserve) -> Result<Reserved, Failure> {
    label::check(&request.label)?;
    let caller = caller(shared, &request.caller);
    let holding = shared
        .store
        .holding(&request.label, request.principal.as_deref())?;
    observe_all(shared, holding)?;
    let start = shared
        .store
        .reserve(request, &caller, &ids::uuid()?, clock::now()?)?;
    // Signed afresh for every answer, and never kept.
    let token = shared.signing.sign(&start.principal, &start.id)?;
    Ok(Reserved { start, token })
}

/// Who asks: the Agent a token crew's key signed names, else a host agent (noting a token crew
/// could not check), else the Operator.
fn caller(shared: &Shared, asking: &Asking) -> Caller {
    if let Some(token) = &asking.token {
        if let Some(checked) = shared.signing.check(token)
            && let Some(parent_start) = checked.start
        {
            return Caller::Agent {
                parent_principal: checked.principal.to_string(),
                parent_start,
            };
        }
        return Caller::HostAgent {
            session: asking.session.clone(),
            unchecked_token: true,
        };
    }
    if asking.agent {
        Caller::HostAgent {
            session: asking.session.clone(),
            unchecked_token: false,
        }
    } else {
        Caller::Operator
    }
}

pub(super) fn report_place(shared: &Shared, request: &ReportPlace) -> Result<Start, Failure> {
    shared
        .store
        .report_place(start_id(&request.start)?, &request.place)
}

pub(super) fn settle(shared: &Shared, request: &Settle) -> Result<Start, Failure> {
    shared.store.settle(
        start_id(&request.start)?,
        request.state,
        request.reason.as_deref(),
        clock::now()?,
    )
}

pub(super) fn show(shared: &Shared, request: &Show) -> Result<Shown, Failure> {
    let start = shared.store.find(&Selector::parse(&request.selector))?;
    let start = observe(shared, start)?;
    Ok(Shown { start })
}

pub(super) fn list(shared: &Shared, request: &List) -> Result<Listed, Failure> {
    let mut agents = observe_all(shared, shared.store.list(request.all)?)?;
    if !request.all {
        agents.retain(|start| start.state.is_running());
    }
    Ok(Listed { agents })
}

/// The Start to stop, once observed: Running, or Ended. Any other is refused.
pub(super) fn stop_handle(shared: &Shared, request: &StopHandle) -> Result<Shown, Failure> {
    let start = shared.store.find(&Selector::running(&request.selector))?;
    let start = observe(shared, start)?;
    if start.state.is_running() || start.state == State::Ended {
        return Ok(Shown { start });
    }
    Err(Failure::refused(format!(
        "{} is not Running: it is {}.",
        start.id,
        start.state.name()
    ))
    .hint(format!("forge-crew show {}", start.id)))
}

pub(super) fn stopped(shared: &Shared, request: &Stopped) -> Result<Start, Failure> {
    shared
        .store
        .stopped(start_id(&request.start)?, clock::now()?)
}

/// A piece of a headless Start's log. A log not yet written is empty.
pub(super) fn logs(shared: &Shared, request: &Logs) -> Result<LogPiece, Failure> {
    let start = shared.store.find(&Selector::parse(&request.selector))?;
    if start.terminal != Terminal::Headless {
        return Err(Failure::refused(format!(
            "{} runs in a herdr tab, which keeps no log; look at its tab.",
            start.id
        )));
    }
    let path = shared
        .directory
        .join(paths::LOGS)
        .join(format!("{}.log", start.id));
    let mut bytes = Vec::new();
    match File::open(&path) {
        Ok(mut file) => {
            let read = file
                .seek(SeekFrom::Start(request.from))
                .and_then(|_| file.take(LOG_PIECE).read_to_end(&mut bytes));
            read.map_err(|error| unreadable(&start, &error))?;
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(unreadable(&start, &error)),
    }
    // A character cut in two at the end waits for the next piece; other bad bytes are replaced.
    let whole = match std::str::from_utf8(&bytes) {
        Err(error) if error.error_len().is_none() && error.valid_up_to() > 0 => error.valid_up_to(),
        _ => bytes.len(),
    };
    bytes.truncate(whole);
    let next = request.from + u64::try_from(whole).unwrap_or(0);
    Ok(LogPiece {
        start,
        text: String::from_utf8_lossy(&bytes).into_owned(),
        next,
    })
}

fn unreadable(start: &Start, error: &std::io::Error) -> Failure {
    Failure::new(
        Word::StorageError,
        format!(
            "the daemon could not read the log of {} ({error}).",
            start.id
        ),
    )
}

pub(super) fn start_id(text: &str) -> Result<StartId, Failure> {
    text.parse()
        .map_err(|()| Failure::new(Word::UnknownStart, format!("{text} is no Start id.")))
}
