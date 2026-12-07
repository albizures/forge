//! `forge-records checkout`: a Task's record of where its work happens, guarded on this side by
//! the Workspace Marker above the path.
use crate::{Caller, client::answer, failure::Failure, marker, paths::printable};
use clap::{Args, Subcommand};
use forge_records_rpc::{
    CheckoutApiClient, CheckoutChangedResponse, CheckoutClearRequest, CheckoutSetRequest,
    SelectedRecordRequest,
};
use std::path::{Path, PathBuf};

#[derive(Debug, Args)]
#[command(
    after_long_help = "A Checkout is a Task's record of where its work happens: a Machine and the canonical path of a folder on it. The path must be an existing directory below a .forge-records Workspace Marker naming the Task's Workspace (see forge-records workspace link). The Machine is this host's short name in lowercase unless --machine names another. The Task's id decides the Workspace, so neither command takes --workspace. Records never creates, checks or removes the folder. A Done Task keeps its Checkout unchanged until it is reopened; past Checkouts stay in the Update Log."
)]
pub(crate) struct CheckoutArgs {
    #[command(subcommand)]
    command: CheckoutCommand,
}

#[derive(Debug, Subcommand)]
enum CheckoutCommand {
    /// Record the folder where an Open or In Progress Task's work happens.
    Set {
        task: u64,
        /// The folder; the current directory by default.
        path: Option<PathBuf>,
        /// The Machine the folder is on; this host's short name by default.
        #[arg(long)]
        machine: Option<String>,
        /// Replace a different Checkout the Task already has.
        #[arg(long)]
        replace: bool,
    },
    /// Remove an Open or In Progress Task's Checkout, for instance when its folder is gone.
    Clear { task: u64 },
}

pub(super) async fn run(args: CheckoutArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    if caller.workspace.is_some() {
        return Err(Failure::usage(
            "checkout takes no --workspace: the Task's id decides its Workspace.",
        ));
    }
    let changed = match args.command {
        CheckoutCommand::Set {
            task,
            path,
            machine,
            replace,
        } => set(task, path.as_deref(), machine, replace, caller).await?,
        CheckoutCommand::Clear { task } => answer(CheckoutApiClient::clear(
            &caller.client()?,
            CheckoutClearRequest { task },
        ))
        .await
        .map_err(|failure| with_hint(failure, task))?,
    };
    caller.show(&changed, || render(&changed))
}

async fn set(
    task: u64,
    path: Option<&Path>,
    machine: Option<String>,
    replace: bool,
    caller: &Caller<'_>,
) -> Result<CheckoutChangedResponse, Failure> {
    let folder = marker::canonical_directory(&caller.absolute(path.unwrap_or(Path::new(".")))?)?;
    let shown = printable(&folder.to_string_lossy());
    let path = folder
        .to_str()
        .ok_or_else(|| {
            Failure::refused(
                "invalid-folder",
                format!("{shown} is not valid UTF-8, which a Checkout's path must be."),
            )
        })?
        .to_owned();
    // The walk starts at the path, not the working directory.
    let Some(marker) = marker::nearest(&folder)? else {
        return Err(Failure::refused(
            "checkout-unlinked",
            format!(
                "no Workspace Marker is at or above {shown}; a Checkout must lie in a folder linked with forge-records workspace link."
            ),
        )
        .hint(format!("forge-records workspace link <id> {shown}")));
    };
    let machine = machine.unwrap_or_else(host);
    answer(CheckoutApiClient::set(
        &caller.client()?,
        SelectedRecordRequest::selected(
            marker.workspace,
            CheckoutSetRequest {
                task,
                machine,
                path,
                replace,
            },
        ),
    ))
    .await
    .map_err(|failure| match failure.word.as_str() {
        "checkout-exists" => failure.hint(format!(
            "forge-records checkout set {task} {shown} --replace"
        )),
        "invalid-machine" => failure.hint(format!(
            "forge-records checkout set {task} {shown} --machine <name>"
        )),
        _ => with_hint(failure, task),
    })
}

fn with_hint(failure: Failure, task: u64) -> Failure {
    if failure.word == "record-done" {
        failure.hint(format!(
            "forge-records record reopen {task} --message <why>"
        ))
    } else {
        failure
    }
}

/// This host's short name, up to the first `.`, in lowercase, as the operating system reports it.
fn host() -> String {
    let uname = rustix::system::uname();
    let name = uname.nodename().to_string_lossy();
    name.split('.').next().unwrap_or_default().to_lowercase()
}

fn render(changed: &CheckoutChangedResponse) -> String {
    let task = changed.task;
    match (&changed.checkout, changed.changed) {
        (Some(checkout), true) => format!(
            "Task {task} Checkout {} {}",
            checkout.machine,
            printable(&checkout.path)
        ),
        (Some(checkout), false) => format!(
            "Task {task} already has Checkout {} {}",
            checkout.machine,
            printable(&checkout.path)
        ),
        (None, true) => format!("Cleared Task {task}'s Checkout"),
        (None, false) => format!("Task {task} has no Checkout"),
    }
}
