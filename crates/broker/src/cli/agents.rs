use super::{Caller, ROWS, Stopped, spawn::shown_place};
use crate::{
    clock,
    paths::{self, Env, printable},
    wire::{
        agents::{AgentRow, Agents, ParentRow, SpawnRow},
        sighting::{Route, Sighting},
        spawn::SpawnResult,
    },
};
use std::{
    io::{self, Write},
    path::Path,
};

#[derive(clap::Args)]
pub(super) struct Args {
    /// Only the Agent with this Name, or of the Spawn with this UUID
    name: Option<String>,

    /// List every Agent, with those that are Retired
    #[arg(long)]
    retired: bool,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let Args { name, retired } = args;
    let rows = caller.client()?.call(&Agents {
        name: name.clone(),
        retired,
    })?;
    let out = &mut *caller.stdout;
    if rows.is_empty() {
        writeln!(out, "no Agents are registered")?;
        return Ok(());
    }
    let limit = if retired { usize::MAX } else { ROWS };
    print_agents(&rows, limit, retired, out)?;
    if name.is_some() {
        for row in &rows {
            if let Some(principal) = &row.principal {
                writeln!(out, "\nbound to Principal {principal}")?;
            }
            print_route(row, out)?;
            if let Some(spawn) = &row.spawn {
                print_spawn(spawn, caller.env, out)?;
            }
            print_history(row, limit, out)?;
        }
    }
    Ok(())
}

fn print_agents(
    rows: &[AgentRow],
    limit: usize,
    retired: bool,
    out: &mut dyn Write,
) -> io::Result<()> {
    let (shown, rest) = rows.split_at(limit.min(rows.len()));
    let mut head = vec![
        "NAME", "VENDOR", "SEEN", "STATE", "ROUTE", "WAITING", "PARENT",
    ];
    if retired {
        head.push("RETIRED");
    }
    let cells = shown.iter().map(|row| {
        let mut cells = vec![
            row.name.clone(),
            row.vendor.as_str().to_owned(),
            clock::local(row.last_seen),
            state(row),
            pane(row).unwrap_or_else(|| "-".to_owned()),
            if row.waiting { "yes" } else { "no" }.to_owned(),
            row.parent.clone().unwrap_or_else(|| "-".to_owned()),
        ];
        if retired {
            cells.push(row.retired.map_or_else(|| "-".to_owned(), clock::local));
        }
        (cells, row.directory.as_str())
    });
    print_table(&head, cells, out)?;
    if !rest.is_empty() {
        writeln!(
            out,
            "and {} more; forge-broker agents --retired lists all",
            rest.len()
        )?;
    }
    Ok(())
}

/// What is known of whether its Session runs.
fn state(agent: &AgentRow) -> String {
    if !agent.has_session {
        return "no session".to_owned();
    }
    match agent.sighting {
        Sighting::Unknown => "unknown".to_owned(),
        Sighting::Seen { .. } => "in herdr".to_owned(),
        Sighting::NotFound { since } => {
            format!("unknown, not found in herdr at {}", clock::local(since))
        }
        Sighting::Ended { .. } => "Ended".to_owned(),
    }
}

/// The pane its Session is in, if it was seen there now.
fn pane(agent: &AgentRow) -> Option<String> {
    match (&agent.sighting, &agent.route) {
        (Sighting::Seen { .. }, Some(route)) => route.pane.as_deref().map(printable),
        _ => None,
    }
}

/// Says where its Session was seen last, which need not be now.
fn print_route(agent: &AgentRow, out: &mut dyn Write) -> io::Result<()> {
    let Some(Route { socket, pane, at }) = &agent.route else {
        return Ok(());
    };
    writeln!(
        out,
        "\nlast seen in herdr at {}, in {} of {}",
        clock::local(*at),
        pane.as_deref().map_or_else(
            || "several panes".to_owned(),
            |pane| format!("pane {}", printable(pane))
        ),
        printable(socket)
    )
}

/// Says how it was spawned, and what became of that.
fn print_spawn(spawn: &SpawnRow, env: &Env, out: &mut dyn Write) -> io::Result<()> {
    let parent = match &spawn.parent {
        Some(ParentRow { name, session }) => format!("{name} (Session {session})"),
        None => "the Operator".to_owned(),
    };
    let result = match spawn.result {
        Some((SpawnResult::Started, at)) => format!("started at {}", clock::local(at)),
        Some((SpawnResult::Uncertain(why), at)) => {
            format!("uncertain at {}, {}", clock::local(at), why.told())
        }
        None => "not known yet, as it is still being spawned".to_owned(),
    };
    writeln!(
        out,
        "\nspawned by {parent} at {}: {result}",
        clock::local(spawn.began)
    )?;
    writeln!(
        out,
        "  {}, account {}, in {}",
        spawn.vendor.as_str(),
        paths::shown(Path::new(&spawn.account), env),
        printable(&spawn.directory)
    )?;
    let place = spawn.place.as_ref().map_or_else(
        || "unknown whether a tab was opened".to_owned(),
        shown_place,
    );
    writeln!(
        out,
        "  {place} in workspace {} of {}",
        printable(&spawn.workspace),
        printable(&spawn.herdr)
    )?;
    let arguments = serde_json::Value::from(spawn.arguments.clone()).to_string();
    writeln!(out, "  arguments {}", printable(&arguments))?;
    if let Some(message) = &spawn.message {
        writeln!(out, "  Instructions are {message}")?;
    }
    Ok(())
}

fn print_history(agent: &AgentRow, limit: usize, out: &mut dyn Write) -> io::Result<()> {
    let name = &agent.name;
    let retired = match agent.retired {
        Some(_) => ", which is Retired",
        None => "",
    };
    writeln!(out, "\nSessions of {name}{retired}, the latest first")?;
    let (shown, rest) = agent.sessions.split_at(limit.min(agent.sessions.len()));
    let cells = shown.iter().map(|row| {
        let (began, how_began) = row.began;
        let cells = vec![
            row.session.clone(),
            row.vendor.as_str().to_owned(),
            format!("{} {}", clock::local(began), how_began.as_str()),
            row.closed.map_or_else(
                || "-".to_owned(),
                |(closed, how)| format!("{} {}", clock::local(closed), how.as_str()),
            ),
            clock::local(row.last_seen),
        ];
        (cells, row.directory.as_str())
    });
    print_table(
        &["SESSION", "VENDOR", "BEGAN", "CLOSED", "SEEN"],
        cells,
        out,
    )?;
    if !rest.is_empty() {
        writeln!(
            out,
            "and {} more; forge-broker agents {name} --retired lists all",
            rest.len()
        )?;
    }
    Ok(())
}

/// Prints rows in aligned columns, each ending in a directory.
fn print_table<'a>(
    head: &[&str],
    rows: impl Iterator<Item = (Vec<String>, &'a str)>,
    out: &mut dyn Write,
) -> io::Result<()> {
    let head = head.iter().copied().map(str::to_owned).collect();
    let rows: Vec<(Vec<String>, String)> = std::iter::once((head, "DIRECTORY".to_owned()))
        .chain(rows.map(|(cells, directory)| (cells, printable(directory))))
        .collect();
    let width = |column: usize| rows.iter().map(|(cells, _)| cells[column].len()).max();
    let widths: Vec<usize> = (0..rows[0].0.len())
        .map(|column| width(column).unwrap_or(0))
        .collect();
    for (cells, directory) in &rows {
        for (cell, width) in cells.iter().zip(&widths) {
            write!(out, "{cell:<width$}  ")?;
        }
        writeln!(out, "{directory}")?;
    }
    Ok(())
}
