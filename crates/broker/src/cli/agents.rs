use super::{Caller, ROWS, Stopped};
use crate::{
    clock,
    paths::printable,
    wire::agents::{AgentRow, Agents},
};
use std::io::{self, Write};

#[derive(clap::Args)]
pub(super) struct Args {
    /// Only the Agent with this Name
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
    let mut head = vec!["NAME", "VENDOR", "SEEN", "SESSION", "WAITING"];
    if retired {
        head.push("RETIRED");
    }
    let cells = shown.iter().map(|row| {
        let mut cells = vec![
            row.name.clone(),
            row.vendor.as_str().to_owned(),
            clock::local(row.last_seen),
            yes_or_no(row.has_session),
            yes_or_no(row.waiting),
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

fn yes_or_no(yes: bool) -> String {
    if yes { "yes" } else { "no" }.to_owned()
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
