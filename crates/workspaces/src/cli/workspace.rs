//! `forge-workspaces workspace`: registering Workspaces on this machine, and moving and removing
//! them.
use super::{Caller, Stopped, text};
use crate::{
    paths::printable,
    wire::workspace::{AddWorkspace, ListWorkspaces, MoveWorkspace, RemoveWorkspace},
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
    /// Re-point a Workspace at a new root, where every Project's Repository is at its same
    /// relative path. Refused while the Workspace has Managed Worktrees
    Move(MoveArgs),
    /// Remove a Workspace and its Projects. Refused while the Workspace has Managed Worktrees;
    /// its folders are left as they are
    Remove(RemoveArgs),
}

#[derive(clap::Args)]
struct AddArgs {
    /// The Workspace Id: 1 to 64 ASCII letters, digits, '-' and '_', starting with a letter or digit
    id: String,
    /// The Workspace Root, an existing directory [default: the current directory]
    root: Option<PathBuf>,
}

#[derive(clap::Args)]
struct MoveArgs {
    /// The Workspace Id
    id: String,
    /// The new Workspace Root, an existing directory
    new_root: PathBuf,
}

#[derive(clap::Args)]
struct RemoveArgs {
    /// The Workspace Id
    id: String,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Add(args) => add(args, caller),
        Command::List => list(caller),
        Command::Move(args) => r#move(args, caller),
        Command::Remove(args) => remove(args, caller),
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

fn r#move(args: MoveArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let root = caller.absolute(&args.new_root)?;
    let moved = caller.client()?.call(&MoveWorkspace {
        id: args.id,
        root: text(&root)?,
    })?;
    let workspace = moved.workspace;
    let json = json!({"workspace": workspace, "moved": moved.moved});
    caller.show(&json, || {
        let (id, root) = (&workspace.id, printable(&workspace.root));
        if moved.moved {
            format!("moved Workspace {id} to {root}\n")
        } else {
            format!("Workspace {id} was already at {root}\n")
        }
    })
}

fn remove(args: RemoveArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let removed = caller.client()?.call(&RemoveWorkspace { id: args.id })?;
    let json = json!({"workspace": removed.id, "removed": removed.removed});
    caller.show(&json, || {
        if removed.removed {
            format!("removed Workspace {} and its Projects\n", removed.id)
        } else {
            format!(
                "no Workspace {} is registered: nothing was removed\n",
                removed.id
            )
        }
    })
}
