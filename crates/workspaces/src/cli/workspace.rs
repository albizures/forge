//! `forge-workspaces workspace`: registering Workspaces on this machine.
use super::{Caller, Stopped, text};
use crate::{
    paths::printable,
    wire::workspace::{AddWorkspace, ListWorkspaces},
};
use serde_json::json;
use std::{fmt::Write as _, path::PathBuf};

#[derive(clap::Args)]
#[command(arg_required_else_help = false)]
pub(super) struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Register a Workspace with its root on this machine
    Add(AddArgs),
    /// List every Workspace with its root
    List,
}

#[derive(clap::Args)]
struct AddArgs {
    /// The Workspace Id: 1 to 64 ASCII letters, digits, '-' and '_', starting with a letter or digit
    id: String,
    /// The Workspace Root, an existing directory [default: the current directory]
    root: Option<PathBuf>,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Add(args) => add(args, caller),
        Command::List => list(caller),
    }
}

fn add(args: AddArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let root = match args.root {
        Some(root) => caller.absolute(&root)?,
        None => caller.current()?,
    };
    let added = caller.client()?.call(&AddWorkspace {
        id: args.id,
        root: text(&root)?,
    })?;
    let workspace = added.workspace;
    let json = json!({"workspace": workspace, "added": added.new});
    caller.show(&json, || {
        let (id, root) = (&workspace.id, printable(&workspace.root));
        if added.new {
            format!("added Workspace {id} at {root}\n")
        } else {
            format!("Workspace {id} was already registered at {root}\n")
        }
    })
}

fn list(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let workspaces = caller.client()?.call(&ListWorkspaces {})?;
    let json = json!({"workspaces": workspaces});
    caller.show(&json, || {
        if workspaces.is_empty() {
            return "no Workspaces are registered. Add one with forge-workspaces workspace add <id> [<root>].\n"
                .to_owned();
        }
        let width = workspaces
            .iter()
            .map(|workspace| workspace.id.as_str().len())
            .chain(["WORKSPACE".len()])
            .max()
            .unwrap_or_default();
        let mut shown = format!("{:width$}  ROOT\n", "WORKSPACE");
        for workspace in &workspaces {
            let _ = writeln!(
                shown,
                "{:width$}  {}",
                workspace.id.as_str(),
                printable(&workspace.root)
            );
        }
        shown
    })
}
