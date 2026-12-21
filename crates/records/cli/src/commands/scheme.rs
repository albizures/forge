//! `forge-records scheme`: the Board's Scheme Versions. A Scheme file is read here and its text
//! sent to the daemon; the file is never read again, so editing it changes nothing until it is
//! registered.
use crate::{Caller, client::answer, failure::Failure};
use clap::{Args, Subcommand};
use forge_records_rpc::{
    SCHEME_NAME, SchemeApiClient, SchemeListingResponse, SchemeShowRequest, SchemeShowResponse,
    SchemeTextRequest, SchemeVersionResponse,
};
use std::path::PathBuf;

#[derive(Debug, Args)]
#[command(
    after_long_help = "A Board has one Record Scheme, default, in numbered Scheme Versions. default@1 is built in. Start from `forge-records scheme show default@1 > board.toml`, edit the file, check it, then register it: it becomes the next version, and new Records pin to it. Records keep the version they opened on. A registered version never changes, and editing the file afterwards does nothing."
)]
pub(crate) struct SchemeArgs {
    #[command(subcommand)]
    command: SchemeCommand,
}

#[derive(Debug, Subcommand)]
enum SchemeCommand {
    /// Register a Scheme file as the next Scheme Version.
    Register {
        /// The Scheme file, in TOML.
        path: PathBuf,
    },
    /// Run every check register runs, and say which version the file would become.
    Check {
        /// The Scheme file, in TOML.
        path: PathBuf,
    },
    /// List every Scheme Version, oldest first, with how many of its Records are not Done.
    List,
    /// Print a Scheme Version as a Scheme file with every default written out.
    Show {
        /// The version, such as default@1; the Current Scheme Version if left out.
        #[arg(value_name = "default@N", value_parser = parse_version)]
        version: Option<SchemeVersionResponse>,
        /// Print the registered file word for word instead.
        #[arg(long)]
        source: bool,
    },
}

/// `default@3` as its name and number.
fn parse_version(text: &str) -> Result<SchemeVersionResponse, String> {
    text.split_once('@')
        .and_then(|(name, number)| {
            Some(SchemeVersionResponse {
                name: name.to_owned(),
                version: number.parse().ok()?,
            })
        })
        .filter(|id| !id.name.is_empty() && id.version >= 1)
        .ok_or_else(|| format!("`{text}` is not a Scheme Version such as default@1"))
}

pub(super) async fn run(args: SchemeArgs, caller: &mut Caller<'_>) -> Result<(), Failure> {
    let client = caller.client()?;
    match args.command {
        SchemeCommand::Register { path } => {
            let text = read(caller, &path)?;
            let registered = answer(client.register(SchemeTextRequest { text })).await?;
            caller.show(&registered, || format!("Registered {registered}"))
        }
        SchemeCommand::Check { path } => {
            let text = read(caller, &path)?;
            let checked = answer(client.check(SchemeTextRequest { text })).await?;
            caller.show(&checked, || format!("Would register {checked}"))
        }
        SchemeCommand::List => {
            let list = answer(SchemeApiClient::list(&client)).await?;
            caller.show(&list, || {
                list.versions
                    .iter()
                    .map(line)
                    .collect::<Vec<_>>()
                    .join("\n")
            })
        }
        SchemeCommand::Show { version, source } => {
            let (name, version) = match version {
                Some(id) => (id.name, Some(id.version)),
                None => (SCHEME_NAME.to_owned(), None),
            };
            let shown = answer(SchemeApiClient::show(
                &client,
                SchemeShowRequest { name, version },
            ))
            .await?;
            if source && shown.source.is_none() {
                let id = shown.id();
                return Err(Failure::refused(
                    "no-source",
                    format!(
                        "{id} is built in and was never registered from a file; `forge-records scheme show {id}` prints it as one"
                    ),
                ));
            }
            // A Scheme file is printed as it is: the registered text word for word, or the
            // canonical file after its header, which ends its last line itself.
            let text = if source {
                shown.source.clone().unwrap_or_default()
            } else {
                format!("# {}\n{}", header(&shown), shown.canonical)
            };
            caller.show_text(&shown, &text)
        }
    }
}

/// The Scheme file's text.
fn read(caller: &Caller<'_>, path: &std::path::Path) -> Result<String, Failure> {
    let path = caller.absolute(path)?;
    std::fs::read_to_string(&path).map_err(|error| {
        Failure::refused(
            "unreadable-scheme-file",
            format!("{} cannot be read: {error}", path.display()),
        )
    })
}

/// `default@2, registered 2026-12-22T14:30Z, current`: the comment `show` prints first.
fn header(shown: &SchemeShowResponse) -> String {
    let mut header = format!(
        "{}, registered {}",
        shown.id(),
        minutes(&shown.registered_at)
    );
    for marker in markers(shown.built_in, shown.current) {
        header.push_str(", ");
        header.push_str(marker);
    }
    header
}

/// `built-in` and `current`, those that hold.
fn markers(built_in: bool, current: bool) -> Vec<&'static str> {
    [(built_in, "built-in"), (current, "current")]
        .into_iter()
        .filter_map(|(holds, marker)| holds.then_some(marker))
        .collect()
}

/// A stored registration time to the minute: `2026-12-22T14:30Z`.
fn minutes(registered_at: &str) -> String {
    match registered_at.get(..16) {
        Some(minute) if registered_at.ends_with('Z') => format!("{minute}Z"),
        _ => registered_at.to_owned(),
    }
}

/// `default@2  2026-12-22T14:30Z  current  7 open Records`.
fn line(listed: &SchemeListingResponse) -> String {
    let mut fields = vec![listed.id().to_string(), minutes(&listed.registered_at)];
    let markers = markers(listed.built_in, listed.current);
    if !markers.is_empty() {
        fields.push(markers.join(", "));
    }
    let noun = if listed.open_records == 1 {
        "Record"
    } else {
        "Records"
    };
    fields.push(format!("{} open {noun}", listed.open_records));
    fields.join("  ")
}
