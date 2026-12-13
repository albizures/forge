//! `forge-memory project`: registering Projects, listing and removing them.
use super::{Caller, Stopped};
use crate::wire::project::{AddProject, ListProjects, RemoveProject};
use serde_json::json;
use std::fmt::Write as _;

#[derive(clap::Args)]
#[command(arg_required_else_help = false)]
pub(super) struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Register a Project. Registering it again changes nothing
    Add(AddArgs),
    /// List every Project
    List,
    /// Remove a Project
    Remove(RemoveArgs),
}

#[derive(clap::Args)]
struct AddArgs {
    /// The Project Id: 1 to 64 ASCII letters, digits, '-' and '_', starting with a letter or digit
    id: String,
}

#[derive(clap::Args)]
struct RemoveArgs {
    /// The Project Id
    id: String,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Add(args) => add(args, caller),
        Command::List => list(caller),
        Command::Remove(args) => remove(args, caller),
    }
}

fn add(args: AddArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let added = caller.client()?.call(&AddProject { id: args.id })?;
    let json = json!({"project": added.project});
    caller.show(&json, || {
        let id = &added.project.id;
        if added.new {
            format!("added Project {id}\n")
        } else {
            format!("Project {id} was already registered\n")
        }
    })
}

fn list(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let projects = caller.client()?.call(&ListProjects {})?;
    let json = json!({"projects": projects});
    caller.show(&json, || {
        if projects.is_empty() {
            return "no Projects are registered. Add one with forge-memory project add <id>.\n"
                .to_owned();
        }
        let mut shown = String::new();
        for project in &projects {
            let _ = writeln!(shown, "{}", project.id);
        }
        shown
    })
}

fn remove(args: RemoveArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let removed = caller.client()?.call(&RemoveProject { id: args.id })?;
    // `removed` is always true: a Project that is not registered is refused.
    let json = json!({"project": removed.id, "removed": true});
    caller.show(&json, || format!("removed Project {}\n", removed.id))
}
