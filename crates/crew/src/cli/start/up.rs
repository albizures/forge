//! `forge-crew up`: brings up a Roster, one Start per entry whose Label is not Running. The whole
//! Roster is checked before anything starts; then each entry is started as `start` would, carrying
//! on past one that fails.
use super::{Args as StartArgs, begin};
use crate::{
    cli::{Caller, Stopped},
    failure::{Failure, Word},
    kind::{Kind, Terminal},
    label, native,
    paths::printable,
    wire::starts::{Show, Start, State},
};
use serde::Serialize;
use std::{
    fmt::Write,
    path::{Path, PathBuf},
};
use toml_edit::{Item, TableLike, Value};

#[derive(clap::Args)]
pub(in crate::cli) struct Args {
    /// The Roster: a TOML file with one [[agent]] per Agent
    #[arg(value_name = "ROSTER")]
    roster: PathBuf,
    /// Bring up only the entry with this Label; give it again for more
    #[arg(long, value_name = "LABEL")]
    only: Vec<String>,
    /// Give each Agent a new Principal, rather than that of its Label's latest Start
    #[arg(long)]
    fresh: bool,
    #[arg(
        long,
        value_name = "PATH",
        help = "The herdr to open tabs in [default: yours, HERDR_SOCKET_PATH]"
    )]
    herdr_socket: Option<PathBuf>,
    #[arg(
        long,
        value_name = "ID",
        help = "The herdr workspace to open tabs in [default: yours, HERDR_WORKSPACE_ID, if the herdr is yours]"
    )]
    workspace: Option<String>,
    /// Start even where the account has not trusted the working folder; an Agent may then stop at
    /// a trust prompt nobody sees
    #[arg(long)]
    skip_trust_check: bool,
}

/// One `[[agent]]` of a Roster, with its paths made absolute.
struct Entry {
    label: String,
    kind: Kind,
    terminal: Terminal,
    /// The Workshop of `isolation = "workshop:<name>"`, or none.
    workshop: Option<String>,
    folder: PathBuf,
    flags: Vec<String>,
    account: Option<PathBuf>,
    prompt: Option<String>,
    prompt_file: Option<PathBuf>,
}

/// What became of one entry.
#[derive(Serialize)]
struct Line {
    label: String,
    /// The Start that runs it: the new one, or the Running one it was skipped for.
    start: Option<String>,
    /// The entry's State: its Start's, or `failed` when no Start came of it.
    state: State,
    /// Why it was not started, when it was skipped.
    skipped: Option<String>,
    /// Why it failed, or may not run.
    reason: Option<String>,
}

#[derive(Serialize)]
struct Brought {
    entries: Vec<Line>,
}

const KEYS: &str =
    "label, kind, terminal, isolation, folder, flags, account, prompt and prompt_file";

pub(in crate::cli) fn run(args: &Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let path = caller.absolute(&args.roster)?;
    let entries = read(&path)?;
    for only in &args.only {
        if !entries.iter().any(|entry| &entry.label == only) {
            return Err(Failure::refused(format!(
                "the Roster has no entry with the Label {}.",
                printable(only)
            ))
            .into());
        }
    }
    let lines: Vec<Line> = entries
        .iter()
        .filter(|entry| args.only.is_empty() || args.only.contains(&entry.label))
        .map(|entry| bring_up(entry, args, caller))
        .collect();
    let failed = lines
        .iter()
        .filter(|line| line.state == State::Failed)
        .count();
    let uncertain = lines
        .iter()
        .filter(|line| {
            line.skipped.is_none() && matches!(line.state, State::Uncertain | State::Reserved)
        })
        .count();
    let total = lines.len();
    let brought = Brought { entries: lines };
    caller.show(&brought, || {
        brought
            .entries
            .iter()
            .fold(String::new(), |mut text, line| {
                let _ = writeln!(text, "{}", shown(line));
                text
            })
    })?;
    if failed > 0 {
        return Err(Failure::new(
            Word::Failed,
            format!("{failed} of {total} Roster entries failed; the others were brought up."),
        )
        .hint("forge-crew agents --all")
        .into());
    }
    if uncertain > 0 {
        return Err(Failure::new(
            Word::Uncertain,
            format!("{uncertain} of {total} Roster entries may be running, but crew cannot tell."),
        )
        .hint("forge-crew agents")
        .into());
    }
    Ok(())
}

/// One entry: skipped if its Label is Running, else started as the Principal of its Label's latest
/// Start, or a new one.
fn bring_up(entry: &Entry, args: &Args, caller: &Caller<'_>) -> Line {
    let failed = |failure: Failure| Line {
        label: entry.label.clone(),
        start: None,
        state: if failure.word == Word::Uncertain {
            State::Uncertain
        } else {
            State::Failed
        },
        skipped: None,
        reason: Some(format!("{}: {}", failure.word.text(), failure.message)),
    };
    let latest = match caller.client().and_then(|client| {
        client.call(&Show {
            selector: entry.label.clone(),
        })
    }) {
        Ok(shown) => Some(shown.start),
        Err(failure) if failure.word == Word::UnknownStart => None,
        Err(failure) => return failed(failure),
    };
    if let Some(latest) = &latest
        && latest.state.is_running()
    {
        return Line {
            label: entry.label.clone(),
            start: Some(latest.id.clone()),
            state: latest.state,
            skipped: Some(format!("{} is Running", latest.id)),
            reason: None,
        };
    }
    if let Some(workshop) = &entry.workshop {
        return failed(Failure::new(
            Word::Unsupported,
            format!(
                "Workshop Isolation (workshop {}) is not yet supported.",
                printable(workshop)
            ),
        ));
    }
    let start = StartArgs {
        kind: entry.kind,
        label: entry.label.clone(),
        cwd: Some(entry.folder.clone()),
        terminal: entry.terminal,
        herdr_socket: args.herdr_socket.clone(),
        workspace: args.workspace.clone(),
        prompt: entry.prompt.clone(),
        prompt_file: entry.prompt_file.clone(),
        principal: latest
            .filter(|_| !args.fresh)
            .map(|latest| latest.principal),
        account: entry.account.clone(),
        skip_trust_check: args.skip_trust_check,
        native_flags: entry.flags.clone(),
    };
    match begin(&start, caller) {
        Ok(start) => started(entry, &start),
        Err(failure) => failed(failure),
    }
}

fn started(entry: &Entry, start: &Start) -> Line {
    let reason = match start.state {
        State::Failed | State::Uncertain | State::Reserved => Some(
            start
                .reason
                .clone()
                .unwrap_or_else(|| "crew was not told why".to_owned()),
        ),
        _ => None,
    };
    Line {
        label: entry.label.clone(),
        start: Some(start.id.clone()),
        state: start.state,
        skipped: None,
        reason,
    }
}

/// `<label>  <start id, or skip reason>  <state>`, with the reason for a Start that failed or may
/// not run.
fn shown(line: &Line) -> String {
    let what = match (&line.skipped, &line.start) {
        (Some(skipped), _) => format!("skipped: {skipped}"),
        (None, Some(start)) => start.clone(),
        (None, None) => "not started".to_owned(),
    };
    let mut text = format!("{}  {what}  {}", line.label, line.state.name());
    if let Some(reason) = &line.reason {
        let _ = write!(text, ": {}", printable(reason));
    }
    text
}

/// Reads and checks the whole Roster. Anything wrong in any entry refuses it all.
fn read(path: &Path) -> Result<Vec<Entry>, Failure> {
    let name = printable(&path.to_string_lossy());
    let invalid =
        |why: String| Failure::new(Word::RosterInvalid, format!("the Roster {name} {why}"));
    let text = std::fs::read_to_string(path)
        .map_err(|error| invalid(format!("cannot be read ({error}).")))?;
    let document = toml_edit::Document::parse(text.as_str()).map_err(|error| {
        let error = error.to_string();
        let first = error.lines().next().unwrap_or_default().trim().to_owned();
        invalid(format!("is not TOML ({}).", printable(&first)))
    })?;
    // Paths in it are relative to its own folder.
    let folder = path.parent().unwrap_or(Path::new("/"));
    let mut entries: Vec<Entry> = Vec::new();
    for (key, item) in document.as_table() {
        if key != "agent" {
            return Err(invalid(format!(
                "has the unknown key {}; a Roster holds only [[agent]] entries.",
                printable(key)
            )));
        }
        let tables = item
            .as_array_of_tables()
            .ok_or_else(|| invalid("has agent, which is not [[agent]] entries.".to_owned()))?;
        for (index, table) in tables.iter().enumerate() {
            let entry = entry(table, folder)
                .map_err(|why| invalid(format!("entry {}: {why}", index + 1)))?;
            if entries.iter().any(|other| other.label == entry.label) {
                return Err(invalid(format!(
                    "has the Label {} twice; each entry's Label is its own.",
                    entry.label
                )));
            }
            entries.push(entry);
        }
    }
    if entries.is_empty() {
        return Err(invalid("holds no [[agent]] entry.".to_owned()));
    }
    Ok(entries)
}

/// One `[[agent]]` table, or why it is none.
fn entry(table: &dyn TableLike, folder: &Path) -> Result<Entry, String> {
    let mut label = None;
    let mut kind = None;
    let mut entry = Entry {
        label: String::new(),
        kind: Kind::Claude,
        terminal: Terminal::Herdr,
        workshop: None,
        folder: folder.to_owned(),
        flags: Vec::new(),
        account: None,
        prompt: None,
        prompt_file: None,
    };
    for (key, item) in table.iter() {
        match key {
            "label" => label = Some(text(key, item)?),
            "kind" => {
                let name = text(key, item)?;
                kind = Some(
                    Kind::ALL
                        .into_iter()
                        .find(|kind| kind.name() == name)
                        .ok_or_else(|| {
                            format!("kind is {}; it is claude or pi.", printable(&name))
                        })?,
                );
            }
            "terminal" => {
                entry.terminal = match text(key, item)?.as_str() {
                    "herdr" => Terminal::Herdr,
                    "headless" => Terminal::Headless,
                    other => {
                        return Err(format!(
                            "terminal is {}; it is herdr or headless.",
                            printable(other)
                        ));
                    }
                };
            }
            "isolation" => {
                let isolation = text(key, item)?;
                entry.workshop = match isolation.strip_prefix("workshop:") {
                    _ if isolation == "none" => None,
                    Some(workshop) if !workshop.is_empty() => Some(workshop.to_owned()),
                    _ => {
                        return Err(format!(
                            "isolation is {}; it is none or workshop:<name>.",
                            printable(&isolation)
                        ));
                    }
                };
            }
            "folder" => entry.folder = folder.join(text(key, item)?),
            "account" => entry.account = Some(folder.join(text(key, item)?)),
            "prompt" => entry.prompt = Some(text(key, item)?),
            "prompt_file" => entry.prompt_file = Some(folder.join(text(key, item)?)),
            "flags" => {
                let not_list = || "flags is not a list of text.".to_owned();
                let array = item
                    .as_value()
                    .and_then(Value::as_array)
                    .ok_or_else(not_list)?;
                entry.flags = array
                    .iter()
                    .map(|flag| flag.as_str().map(str::to_owned).ok_or_else(not_list))
                    .collect::<Result<_, _>>()?;
            }
            _ => {
                return Err(format!(
                    "has the unknown key {}; the keys are {KEYS}.",
                    printable(key)
                ));
            }
        }
    }
    if entry.prompt.is_some() && entry.prompt_file.is_some() {
        return Err("has both prompt and prompt_file; give one at most.".to_owned());
    }
    entry.label = label.ok_or("has no label.")?;
    label::check(&entry.label).map_err(|failure| failure.message)?;
    entry.kind = kind.ok_or("has no kind.")?;
    native::check(entry.kind, &entry.flags).map_err(|failure| failure.message)?;
    Ok(entry)
}

fn text(key: &str, item: &Item) -> Result<String, String> {
    item.as_str()
        .map(str::to_owned)
        .ok_or_else(|| format!("{key} is not text."))
}
