use super::{Caller, Stopped};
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

/// Rows a list shows before it only counts the rest.
const ROWS: usize = 20;

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let rows = caller.client()?.call(&Agents {
        name: args.name,
        retired: args.retired,
    })?;
    let shown = if args.retired { rows.len() } else { ROWS };
    let (rows, rest) = rows.split_at(shown.min(rows.len()));
    print(rows, caller.stdout)?;
    if !rest.is_empty() {
        writeln!(
            caller.stdout,
            "and {} more; broker agents --retired lists all",
            rest.len()
        )?;
    }
    Ok(())
}

fn print(rows: &[AgentRow], out: &mut dyn Write) -> io::Result<()> {
    if rows.is_empty() {
        return writeln!(out, "no Agents are registered");
    }
    let cells: Vec<[String; 3]> = std::iter::once(["NAME", "VENDOR", "SEEN"].map(str::to_owned))
        .chain(rows.iter().map(|row| {
            [
                row.name.clone(),
                row.vendor.as_str().to_owned(),
                clock::local(row.last_seen),
            ]
        }))
        .collect();
    let width = |column: usize| cells.iter().map(|row| row[column].len()).max().unwrap_or(0);
    let widths = [width(0), width(1), width(2)];
    let directories = std::iter::once("DIRECTORY".to_owned())
        .chain(rows.iter().map(|row| printable(&row.directory)));
    for (row, directory) in cells.iter().zip(directories) {
        for (cell, width) in row.iter().zip(widths) {
            write!(out, "{cell:<width$}  ")?;
        }
        writeln!(out, "{directory}")?;
    }
    Ok(())
}
