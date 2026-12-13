//! `forge-workspaces project`: registering the Projects of a Workspace, each with its Repository.
use super::{Caller, Stopped, text};
use crate::{
    failure::{Failure, Word},
    ids::Id,
    paths::printable,
    suggest,
    wire::project::{
        AddProject, EditProject, ListProjectLinks, ListProjects, MoveProject, Project,
        RemoveProject, ShowProject,
    },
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
    /// Register a Project with its Repository
    Add(AddArgs),
    /// List the Workspace's Projects, or every Workspace's
    List(ListArgs),
    /// Show one Project
    Info(InfoArgs),
    /// Set or clear a Project's Setup Hook
    Edit(EditArgs),
    /// Re-point a Project at its Repository's new place in the same Workspace Root. Refused while
    /// the Project has Managed Worktrees
    Move(MoveArgs),
    /// Remove a Project from the Workspace. Refused while the Project has Managed Worktrees; its
    /// Repository is left as it is
    Remove(RemoveArgs),
}

#[derive(clap::Args)]
struct AddArgs {
    /// The Project Id: 1 to 64 ASCII letters, digits, '-' and '_', starting with a letter or digit
    project: String,
    /// The Repository: the top level of a repository's main worktree, inside the Workspace Root
    /// [default: the current directory]
    path: Option<PathBuf>,
    /// A command that prepares each new Managed Worktree, run with `sh -c`
    #[arg(long, value_name = "COMMAND")]
    setup_hook: Option<String>,
}

#[derive(clap::Args)]
struct ListArgs {
    /// List the Projects of every Workspace on this machine, from any directory. Not with
    /// --workspace
    #[arg(long)]
    all_workspaces: bool,
}

#[derive(clap::Args)]
struct InfoArgs {
    /// The Project Id
    project: String,
}

#[derive(clap::Args)]
#[command(group(clap::ArgGroup::new("hook").required(true).args(["setup_hook", "clear_setup_hook"])))]
struct EditArgs {
    /// The Project Id
    project: String,
    /// Run this command, with `sh -c`, to prepare each new Managed Worktree
    #[arg(long, value_name = "COMMAND")]
    setup_hook: Option<String>,
    /// Run no Setup Hook
    #[arg(long)]
    clear_setup_hook: bool,
}

#[derive(clap::Args)]
struct MoveArgs {
    /// The Project Id
    project: String,
    /// The Repository's new place: the top level of a repository's main worktree, inside the
    /// Workspace Root
    new_path: PathBuf,
}

#[derive(clap::Args)]
struct RemoveArgs {
    /// The Project Id
    project: String,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Add(args) => add(args, caller),
        Command::List(ListArgs {
            all_workspaces: true,
        }) => list_all(caller),
        Command::List(_) => list(caller),
        Command::Info(args) => info(args, caller),
        Command::Edit(args) => edit(args, caller),
        Command::Move(args) => r#move(args, caller),
        Command::Remove(args) => remove(args, caller),
    }
}

fn add(args: AddArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let path = match args.path {
        Some(path) => caller.absolute(&path)?,
        None => caller.current()?,
    };
    let added = caller.client()?.call(&AddProject {
        scope: caller.scope()?,
        project: args.project,
        path: text(&path)?,
        setup_hook: args.setup_hook,
    })?;
    let project = added.project;
    let json =
        json!({"project": project, "added": added.new, "other_workspaces": added.other_workspaces});
    caller.show(&json, || {
        let (id, workspace) = (&project.id, &project.workspace);
        let repository = printable(&project.repository);
        let done = if added.new {
            format!(
                "added Project {id} to Workspace {workspace} with its Repository at {repository}\n"
            )
        } else {
            format!(
                "Project {id} was already registered in Workspace {workspace} with its Repository at {repository}\n"
            )
        };
        done + &others(&added.other_workspaces)
    })
}

fn list(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let listed = caller.client()?.call(&ListProjects {
        scope: caller.scope()?,
    })?;
    let json = json!({"workspace": listed.workspace, "projects": listed.projects});
    caller.show(&json, || {
        if listed.projects.is_empty() {
            return format!(
                "Workspace {} has no Projects. Add one with {}.\n",
                listed.workspace,
                suggest::in_workspace(
                    &listed.workspace,
                    &["project", "add", "<project-id>", "[<path>]"]
                )
            );
        }
        table(
            ["PROJECT", "REPOSITORY", "SETUP HOOK", "FACTS"],
            listed.projects.iter().map(|project| {
                [
                    project.id.to_string(),
                    printable(&project.repository),
                    has_setup_hook(project),
                    facts(project),
                ]
            }),
        )
    })
}

fn list_all(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    // Clap does not see a global flag given before the subcommand as a conflict.
    if caller.workspace.is_some() {
        return Err(Failure::new(
            Word::Usage,
            "--all-workspaces lists the Projects of every Workspace, so --workspace cannot be given with it.",
        )
        .into());
    }
    let project_links = caller.client()?.call(&ListProjectLinks {})?;
    let json = json!({"projects": project_links});
    caller.show(&json, || {
        if project_links.is_empty() {
            return "no Projects are linked on this machine. Add one with forge-workspaces project add <project-id> [<path>] --workspace <workspace-id>.\n"
                .to_owned();
        }
        table(
            [
                "PROJECT",
                "WORKSPACE",
                "REPOSITORY",
                "SETUP HOOK",
                "FACTS",
            ],
            project_links.iter().map(|project| {
                [
                    project.id.to_string(),
                    project.workspace.to_string(),
                    printable(&project.repository),
                    has_setup_hook(project),
                    facts(project),
                ]
            }),
        )
    })
}

/// Lines up rows in columns under their headings.
fn table<const COLUMNS: usize>(
    headings: [&str; COLUMNS],
    rows: impl Iterator<Item = [String; COLUMNS]>,
) -> String {
    let rows: Vec<_> = std::iter::once(headings.map(str::to_owned))
        .chain(rows)
        .collect();
    let mut widths = [0; COLUMNS];
    for row in &rows {
        for (width, cell) in widths.iter_mut().zip(row) {
            *width = cell.chars().count().max(*width);
        }
    }
    let mut shown = String::new();
    for row in &rows {
        let mut line = String::new();
        for (width, cell) in widths.iter().zip(row) {
            let _ = write!(line, "{cell:width$}  ");
        }
        let _ = writeln!(shown, "{}", line.trim_end());
    }
    shown
}

fn info(args: InfoArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let info = caller.client()?.call(&ShowProject {
        scope: caller.scope()?,
        project: args.project,
    })?;
    let json = json!({"project": info.project, "managed_worktrees": info.managed_worktrees, "other_workspaces": info.other_workspaces});
    caller.show(&json, || {
        let project = &info.project;
        let mut shown = format!(
            "project            {}\nworkspace          {}\nrepository         {}\nrepository path    {}\nsetup hook         {}\nmanaged worktrees  {}\n",
            project.id,
            project.workspace,
            printable(&project.repository),
            printable(&project.repository_path),
            project
                .setup_hook
                .as_deref()
                .map_or_else(|| "none".to_owned(), printable),
            info.managed_worktrees,
        );
        if !info.other_workspaces.is_empty() {
            let _ = writeln!(shown, "other workspaces   {}", ids(&info.other_workspaces));
        }
        if !project.facts.is_empty() {
            let _ = writeln!(shown, "facts              {}", facts(project));
        }
        shown
    })
}

fn edit(args: EditArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    // Clap allows exactly one of the two.
    let setup_hook = if args.clear_setup_hook {
        None
    } else {
        args.setup_hook
    };
    let project = caller.client()?.call(&EditProject {
        scope: caller.scope()?,
        project: args.project,
        setup_hook,
    })?;
    let json = json!({"project": project});
    caller.show(&json, || match &project.setup_hook {
        Some(hook) => format!(
            "Project {} in Workspace {} now has the Setup Hook {}\n",
            project.id,
            project.workspace,
            printable(hook)
        ),
        None => format!(
            "Project {} in Workspace {} now has no Setup Hook\n",
            project.id, project.workspace
        ),
    })
}

fn r#move(args: MoveArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let path = caller.absolute(&args.new_path)?;
    let moved = caller.client()?.call(&MoveProject {
        scope: caller.scope()?,
        project: args.project,
        path: text(&path)?,
    })?;
    let project = moved.project;
    let json = json!({"project": project, "moved": moved.moved});
    caller.show(&json, || {
        let (id, workspace) = (&project.id, &project.workspace);
        let repository = printable(&project.repository);
        if moved.moved {
            format!(
                "moved Project {id} in Workspace {workspace} to its Repository at {repository}\n"
            )
        } else {
            format!("Project {id} in Workspace {workspace} was already at {repository}\n")
        }
    })
}

fn remove(args: RemoveArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let removed = caller.client()?.call(&RemoveProject {
        scope: caller.scope()?,
        project: args.project,
    })?;
    // `removed` is always true: a Project that is not registered is refused.
    let json = json!({"project": removed.project, "removed": true, "workspace": removed.workspace, "other_workspaces": removed.other_workspaces});
    caller.show(&json, || {
        let left = if removed.other_workspaces.is_empty() {
            "That was its last Project Link: no Workspace links it now\n".to_owned()
        } else {
            others(&removed.other_workspaces)
        };
        format!(
            "removed Project {} from Workspace {}\n{left}",
            removed.project, removed.workspace
        )
    })
}

/// The line that names the other Workspaces that link a Project; nothing when there are none.
fn others(workspaces: &[Id]) -> String {
    if workspaces.is_empty() {
        return String::new();
    }
    format!("Other Workspaces that link it: {}\n", ids(workspaces))
}

fn ids(ids: &[Id]) -> String {
    ids.iter().map(Id::as_str).collect::<Vec<_>>().join(", ")
}

fn has_setup_hook(project: &Project) -> String {
    let has = if project.setup_hook.is_some() {
        "yes"
    } else {
        "no"
    };
    has.to_owned()
}

fn facts(project: &Project) -> String {
    project
        .facts
        .iter()
        .map(|fact| fact.text())
        .collect::<Vec<_>>()
        .join(",")
}
