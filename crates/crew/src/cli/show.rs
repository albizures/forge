//! `forge-crew show` and `forge-crew agents`: Starts as crew recorded them.
use super::{Caller, Stopped};
use crate::{
    clock,
    kind::Terminal,
    paths::printable,
    wire::starts::{self, List, Show, Start},
};
use std::fmt::Write;

#[derive(clap::Args)]
pub(super) struct ShowArgs {
    /// A Start id, such as s12, or a Label for its latest Start
    #[arg(value_name = "START|LABEL")]
    selector: String,
}

#[derive(clap::Args)]
pub(super) struct AgentsArgs {
    /// Include Starts that are no longer Running
    #[arg(long)]
    all: bool,
}

pub(super) fn run_show(args: ShowArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let shown = caller.client()?.call(&Show {
        selector: args.selector,
    })?;
    caller.show(&shown, || described(&shown.start))
}

pub(super) fn run_agents(args: &AgentsArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let listed = caller.client()?.call(&List { all: args.all })?;
    caller.show(&listed, || {
        if listed.agents.is_empty() {
            return if args.all {
                "crew has started no Agent.\n".to_owned()
            } else {
                "no Agent is Running.\n".to_owned()
            };
        }
        listed.agents.iter().fold(String::new(), |mut text, start| {
            let _ = writeln!(
                text,
                "{}  {}  {}  {}  {}",
                start.id,
                printable(&start.label),
                start.kind.name(),
                place(start),
                start.state.name()
            );
            text
        })
    })
}

/// The Place, in a few words.
pub(super) fn place(start: &Start) -> String {
    let isolation = start
        .workshop
        .as_ref()
        .map_or_else(String::new, |workshop| {
            format!(" in workshop {}", printable(workshop))
        });
    match start.terminal {
        Terminal::Headless => {
            // In a workshop, the group that matters is the Agent's inside.
            let group = match (&start.workshop, start.place.workshop_group) {
                (Some(_), Some(group)) => format!(", process group {group} inside"),
                (Some(_), None) => String::new(),
                (None, _) => start
                    .place
                    .process_group
                    .map_or_else(String::new, |group| format!(", process group {group}")),
            };
            format!("headless{isolation}{group}")
        }
        Terminal::Herdr => {
            let pane = start
                .place
                .herdr_pane
                .as_ref()
                .map_or_else(String::new, |pane| format!(", pane {}", printable(pane)));
            format!("a herdr tab{isolation}{pane}")
        }
    }
}

/// One Start, a line for each thing known of it.
fn described(start: &Start) -> String {
    let mut lines = vec![
        format!("{} {}", start.id, start.state.name()),
        format!("label      {}", printable(&start.label)),
        format!("kind       {}", start.kind.name()),
        format!("principal  {}", start.principal),
        format!("caller     {}", asked_by(&start.caller)),
        format!("place      {}", place(start)),
        format!("folder     {}", printable(&start.working_folder)),
        format!(
            "flags      {}",
            printable(&serde_json::to_string(&start.native_flags).unwrap_or_default())
        ),
        format!(
            "account    {}",
            start
                .account_folder
                .as_deref()
                .map_or("default".to_owned(), printable)
        ),
        format!("reserved   {}", clock::shown(start.reserved_at)),
    ];
    for (name, time) in [
        ("settled", start.settled_at),
        ("ended", start.ended_at),
        ("stopped", start.stopped_at),
    ] {
        if let Some(time) = time {
            lines.push(format!("{name:<10} {}", clock::shown(time)));
        }
    }
    if let Some(reason) = &start.reason {
        lines.push(format!("reason     {}", printable(reason)));
    }
    lines.join("\n") + "\n"
}

fn asked_by(caller: &starts::Caller) -> String {
    match caller {
        starts::Caller::Operator => "the Operator".to_owned(),
        starts::Caller::HostAgent {
            session,
            unchecked_token,
        } => {
            let mut text = "a host agent crew did not start".to_owned();
            if let Some(session) = session {
                let _ = write!(text, ", session {}", printable(session));
            }
            if *unchecked_token {
                text.push_str(", with a token crew could not check");
            }
            text
        }
        starts::Caller::Agent {
            parent_principal,
            parent_start,
        } => format!("the Agent of {parent_start} (Principal {parent_principal}), its Parent"),
    }
}
