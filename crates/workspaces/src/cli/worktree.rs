//! `forge-workspaces worktree`: Managed Worktrees of a Project's Repository, at fixed paths.
use super::{Caller, Stopped, setup_hook};
use crate::{
    paths::printable,
    suggest,
    wire::{
        doctor::Doctor,
        recover::RecoverWorktree,
        worktree::{
            CreateWorktree, Fact, ListWorktrees, RemoveWorktree, Safety, ShowWorktree, State,
            Worktree,
        },
    },
};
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
    /// Create a Managed Worktree at <workspace-root>/.forge-workspaces/<project-id>/<worktree-id>
    Create(CreateArgs),
    /// Register again a linked worktree of the Project's Repository found at the fixed path, made
    /// by hand or lost from the store, on whatever branch it has
    Recover(RecoverArgs),
    /// Show one Managed Worktree, with the branch at its HEAD
    Info(InfoArgs),
    /// List the Workspace's Managed Worktrees, with the branch at each HEAD
    List(ListArgs),
    /// Remove a Managed Worktree and its folder, keeping its branch. Refused if it could lose work
    Remove(RemoveArgs),
    /// Report drift between the Managed Worktrees, the Worktree Root and git, each with a command
    /// to run. Changes nothing
    Doctor(DoctorArgs),
}

#[derive(clap::Args)]
struct DoctorArgs {
    /// Only this Project's, by its Project Id
    #[arg(long)]
    project: Option<String>,
}

#[derive(clap::Args)]
struct CreateArgs {
    /// The Project Id
    project: String,
    /// The Worktree Id, unique in the Project: 1 to 64 ASCII letters, digits, '-' and '_',
    /// starting with a letter or digit
    worktree_id: String,
    /// The branch to check out. An existing one is checked out as it is; a new one needs --base
    #[arg(long, required = true)]
    branch: String,
    /// What a new branch starts from. Refused for a branch that exists
    #[arg(long, value_name = "REV")]
    base: Option<String>,
    /// Leave the worktree hook-pending instead of running the Project's Setup Hook. A rerun of
    /// create without it runs the hook
    #[arg(long)]
    no_hook: bool,
}

#[derive(clap::Args)]
struct RecoverArgs {
    /// The Project Id
    project: String,
    /// The Worktree Id whose fixed path holds the worktree
    worktree_id: String,
    /// Run the Project's Setup Hook in it, as create does. Without it, it is ready at once
    #[arg(long)]
    run_hook: bool,
}

#[derive(clap::Args)]
struct InfoArgs {
    /// The Project Id
    project: String,
    /// The Worktree Id
    worktree_id: String,
}

#[derive(clap::Args)]
struct ListArgs {
    /// Only this Project's, by its Project Id
    #[arg(long)]
    project: Option<String>,
}

#[derive(clap::Args)]
struct RemoveArgs {
    /// The Project Id
    project: String,
    /// The Worktree Id
    worktree_id: String,
    /// Remove it even if it is dirty, unpushed or unknown. Never deletes its branch, a locked
    /// worktree, or anything through a link
    #[arg(long)]
    force: bool,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Create(args) => create(args, caller),
        Command::Recover(args) => recover(args, caller),
        Command::Info(args) => info(args, caller),
        Command::List(args) => list(args, caller),
        Command::Remove(args) => remove(args, caller),
        Command::Doctor(args) => doctor(args, caller),
    }
}

fn doctor(args: DoctorArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let report = caller.client()?.call(&Doctor {
        scope: caller.scope()?,
        project: args.project,
    })?;
    let json = json!({"workspace": report.workspace, "findings": report.findings});
    caller.show(&json, || {
        if report.findings.is_empty() {
            return format!("Workspace {}: no drift found.\n", report.workspace);
        }
        let mut shown = String::new();
        for finding in &report.findings {
            let _ = writeln!(
                shown,
                "{}: {}\n  run: {}",
                finding.word.text(),
                printable(&finding.message),
                printable(&finding.suggestion)
            );
        }
        shown
    })
}

fn remove(args: RemoveArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let removed = caller.client()?.call(&RemoveWorktree {
        scope: caller.scope()?,
        project: args.project,
        id: args.worktree_id,
        force: args.force,
    })?;
    let worktree = removed.worktree;
    let json = json!({"worktree": worktree, "deleted_folder": removed.deleted_folder});
    caller.show(&json, || {
        let path = printable(&worktree.path);
        let (project, id) = (&worktree.project, &worktree.id);
        if !removed.deleted_folder {
            return format!(
                "removed Managed Worktree {project} {id}; nothing was deleted at {path}\n"
            );
        }
        let kept = worktree
            .branch
            .as_deref()
            .map_or_else(String::new, |branch| {
                format!("; its branch {} is kept", printable(branch))
            });
        format!("removed Managed Worktree {project} {id} at {path}{kept}\n")
    })
}

fn create(args: CreateArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let created = caller.client()?.call(&CreateWorktree {
        scope: caller.scope()?,
        project: args.project,
        id: args.worktree_id,
        branch: args.branch,
        base: args.base,
    })?;
    let worktree = match &created.setup_hook {
        Some(hook) if !args.no_hook => setup_hook::run(caller, hook, &created.worktree)?,
        _ => created.worktree,
    };
    let json = json!({"worktree": worktree, "created": created.new});
    caller.show(&json, || {
        let done = if created.new {
            "created Managed Worktree"
        } else {
            "Managed Worktree"
        };
        let already = if created.new { "" } else { " already exists" };
        let state = match worktree.state {
            State::Ready => String::new(),
            state => format!(" ({})", state.text()),
        };
        format!(
            "{done} {} {}{already} at {} on branch {}{state}\n",
            worktree.project,
            worktree.id,
            printable(&worktree.path),
            branch(&worktree),
        )
    })
}

fn recover(args: RecoverArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let recovered = caller.client()?.call(&RecoverWorktree {
        scope: caller.scope()?,
        project: args.project,
        id: args.worktree_id,
        run_hook: args.run_hook,
    })?;
    let worktree = match &recovered.setup_hook {
        Some(hook) => setup_hook::run(caller, hook, &recovered.worktree)?,
        None => recovered.worktree,
    };
    let json = json!({"worktree": worktree});
    caller.show(&json, || {
        let state = match worktree.state {
            State::Ready => String::new(),
            state => format!(" ({})", state.text()),
        };
        format!(
            "recovered Managed Worktree {} {} at {} on branch {}{state}\n",
            worktree.project,
            worktree.id,
            printable(&worktree.path),
            branch(&worktree),
        )
    })
}

fn info(args: InfoArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let worktree = caller.client()?.call(&ShowWorktree {
        scope: caller.scope()?,
        project: args.project,
        id: args.worktree_id,
    })?;
    let json = json!({"worktree": worktree});
    caller.show(&json, || {
        format!(
            "project      {}\nworkspace    {}\nworktree id  {}\npath         {}\nstate        {}\nbranch       {}\nsafety       {}: {}\n",
            worktree.project,
            worktree.workspace,
            worktree.id,
            printable(&worktree.path),
            worktree.state.text(),
            branch(&worktree),
            facts(&worktree.safety.facts),
            if worktree.safety.removable {
                "removable".to_owned()
            } else {
                format!("blocked by {}", facts(&worktree.safety.blockers))
            },
        )
    })
}

fn list(args: ListArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let listed = caller.client()?.call(&ListWorktrees {
        scope: caller.scope()?,
        project: args.project,
    })?;
    let json = json!({"workspace": listed.workspace, "worktrees": listed.worktrees});
    caller.show(&json, || {
        if listed.worktrees.is_empty() {
            return format!(
                "Workspace {} has no Managed Worktrees here. Create one with {}.\n",
                listed.workspace,
                suggest::in_workspace(
                    &listed.workspace,
                    &[
                        "worktree",
                        "create",
                        "<project-id>",
                        "<worktree-id>",
                        "--branch",
                        "<branch>"
                    ]
                )
            );
        }
        let rows: Vec<[String; 6]> = listed
            .worktrees
            .iter()
            .map(|worktree| {
                [
                    worktree.project.to_string(),
                    worktree.id.to_string(),
                    worktree.state.text().to_owned(),
                    branch(worktree),
                    removable(&worktree.safety),
                    printable(&worktree.path),
                ]
            })
            .collect();
        let heading =
            ["PROJECT", "WORKTREE", "STATE", "BRANCH", "SAFETY", "PATH"].map(str::to_owned);
        let width = |column: usize| {
            std::iter::once(&heading)
                .chain(&rows)
                .map(|row| row[column].chars().count())
                .max()
                .unwrap_or_default()
        };
        let widths = [width(0), width(1), width(2), width(3), width(4)];
        let mut shown = String::new();
        for row in std::iter::once(&heading).chain(&rows) {
            let _ = writeln!(
                shown,
                "{:w0$}  {:w1$}  {:w2$}  {:w3$}  {:w4$}  {}",
                row[0],
                row[1],
                row[2],
                row[3],
                row[4],
                row[5],
                w0 = widths[0],
                w1 = widths[1],
                w2 = widths[2],
                w3 = widths[3],
                w4 = widths[4],
            );
        }
        shown
    })
}

/// The branch at HEAD, or what stands for none.
fn branch(worktree: &Worktree) -> String {
    worktree
        .branch
        .as_deref()
        .map_or_else(|| "(none)".to_owned(), printable)
}

/// Facts as they are printed, in their order.
fn facts(facts: &[Fact]) -> String {
    facts
        .iter()
        .map(|fact| fact.text())
        .collect::<Vec<_>>()
        .join(", ")
}

/// Whether a Managed Worktree is removable without `--force`, or what blocks it.
fn removable(safety: &Safety) -> String {
    if safety.removable {
        "removable".to_owned()
    } else {
        format!("blocked: {}", facts(&safety.blockers))
    }
}
