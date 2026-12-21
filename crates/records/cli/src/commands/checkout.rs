//! `forge-records checkout`: a Record's note of where its work happens.
use crate::{
    Caller,
    client::answer,
    failure::Failure,
    paths::{printable, printable_path},
};
use clap::{Args, Subcommand};
use forge_records_rpc::{
    CheckoutApiClient, CheckoutChangedResponse, CheckoutClearRequest, CheckoutSetRequest,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Debug, Args)]
#[command(
    after_long_help = "A Checkout says where a Record's work happens: a Machine and the canonical path of a folder on it. Only a Record whose type has the Checkout Capability takes one; on default@1 that is the Task. The path must be an existing directory. The Machine is this host's short name in lowercase unless --machine names another. Records never creates, checks or removes the folder. A Done Record keeps its Checkout unchanged until it is reopened; past Checkouts stay in the Update Log."
)]
pub(crate) struct CheckoutArgs {
    #[command(subcommand)]
    command: CheckoutCommand,
}

#[derive(Debug, Subcommand)]
enum CheckoutCommand {
    /// Record the folder where an Open or In Progress Record's work happens.
    Set {
        record: u64,
        /// The folder; the current directory by default.
        path: Option<PathBuf>,
        /// The Machine the folder is on; this host's short name by default.
        #[arg(long)]
        machine: Option<String>,
        /// Replace a different Checkout the Record already has.
        #[arg(long)]
        replace: bool,
    },
    /// Remove an Open or In Progress Record's Checkout, for instance when its folder is gone.
    Clear { record: u64 },
}

pub(super) async fn run(args: CheckoutArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let changed = match args.command {
        CheckoutCommand::Set {
            record,
            path,
            machine,
            replace,
        } => set(record, path.as_deref(), machine, replace, caller).await?,
        CheckoutCommand::Clear { record } => answer(CheckoutApiClient::clear(
            &caller.client()?,
            CheckoutClearRequest { record },
        ))
        .await
        .map_err(|failure| with_hint(failure, record))?,
    };
    caller.show(&changed, || render(&changed))
}

async fn set(
    record: u64,
    path: Option<&Path>,
    machine: Option<String>,
    replace: bool,
    caller: &Caller<'_>,
) -> Result<CheckoutChangedResponse, Failure> {
    let folder = canonical_directory(&caller.absolute(path.unwrap_or(Path::new(".")))?)?;
    let shown = printable_path(&folder);
    let path = folder
        .to_str()
        .ok_or_else(|| {
            Failure::refused(
                "invalid-folder",
                format!("{shown} is not valid UTF-8, which a Checkout's path must be."),
            )
        })?
        .to_owned();
    let machine = machine.unwrap_or_else(host);
    answer(CheckoutApiClient::set(
        &caller.client()?,
        CheckoutSetRequest {
            record,
            machine,
            path,
            replace,
        },
    ))
    .await
    .map_err(|failure| match failure.word.as_str() {
        "checkout-exists" => failure.hint(format!(
            "forge-records checkout set {record} {shown} --replace"
        )),
        "invalid-machine" => failure.hint(format!(
            "forge-records checkout set {record} {shown} --machine <name>"
        )),
        _ => with_hint(failure, record),
    })
}

/// `folder`, canonical, which must be an existing directory.
/// # Errors
/// `invalid-folder` naming the folder otherwise.
fn canonical_directory(folder: &Path) -> Result<PathBuf, Failure> {
    let canonical = fs::canonicalize(folder).map_err(|error| {
        Failure::refused(
            "invalid-folder",
            format!("{} cannot be resolved ({error}).", printable_path(folder)),
        )
    })?;
    if canonical.is_dir() {
        Ok(canonical)
    } else {
        Err(Failure::refused(
            "invalid-folder",
            format!("{} is not a directory.", printable_path(&canonical)),
        ))
    }
}

fn with_hint(failure: Failure, record: u64) -> Failure {
    failure.hint_on(
        "record-done",
        format!("forge-records record reopen {record} --message <why>"),
    )
}

/// This host's short name, up to the first `.`, in lowercase, as the operating system reports it.
fn host() -> String {
    let uname = rustix::system::uname();
    let name = uname.nodename().to_string_lossy();
    name.split('.').next().unwrap_or_default().to_lowercase()
}

fn render(changed: &CheckoutChangedResponse) -> String {
    let record = changed.record;
    match (&changed.checkout, changed.changed) {
        (Some(checkout), true) => format!(
            "Record {record} Checkout {} {}",
            checkout.machine,
            printable(&checkout.path)
        ),
        (Some(checkout), false) => format!(
            "Record {record} already has Checkout {} {}",
            checkout.machine,
            printable(&checkout.path)
        ),
        (None, true) => format!("Cleared Record {record}'s Checkout"),
        (None, false) => format!("Record {record} has no Checkout"),
    }
}
