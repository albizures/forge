//! The Issuers whose Identity Tokens broker accepts. The Operator's only.
use super::{Caller, Stopped};
use crate::{
    clock,
    failure::Failure,
    identity::check_operator,
    issuers,
    wire::trust::{Issuer, TrustAdd, TrustList, TrustRemove},
};
use clap::Subcommand;
use std::io::{self, Write};

#[derive(clap::Args)]
pub(super) struct Args {
    #[command(subcommand)]
    command: Command,

    /// Manage trust as the Operator (people only); every trust command needs it
    #[arg(long, global = true)]
    operator: bool,
}

#[derive(Subcommand)]
enum Command {
    /// Accept the Identity Tokens this Issuer signs, from the next request on
    Add {
        /// The Issuer's public key, k4.public.…
        key: String,
        /// A short name to remove it by
        #[arg(long)]
        nickname: Option<String>,
    },
    /// Show each trusted Issuer's key id, nickname and when it was added
    List,
    /// Stop accepting an Issuer's tokens, from the next request on
    Remove {
        /// Its key (k4.public.…), key id (k4.pid.…) or nickname
        issuer: String,
    },
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    if !args.operator {
        return Err(Failure::refused("trust is the Operator's, and needs --operator.").into());
    }
    check_operator(caller.env)?;
    match args.command {
        Command::Add { key, nickname } => {
            // Checked here too, so that nothing is sent for a key that the daemon would refuse.
            issuers::key(&key)?;
            if let Some(nickname) = &nickname {
                issuers::nickname(nickname)?;
            }
            let added = caller.client()?.call(&TrustAdd { key, nickname })?;
            writeln!(caller.stdout, "trusted Issuer {}", shown(&added))?;
        }
        Command::List => {
            let listed = caller.client()?.call(&TrustList {})?;
            print_list(&listed, caller.stdout)?;
        }
        Command::Remove { issuer } => {
            let removed = caller.client()?.call(&TrustRemove { issuer })?;
            writeln!(caller.stdout, "no longer trusts Issuer {}", shown(&removed))?;
        }
    }
    Ok(())
}

fn shown(issuer: &Issuer) -> String {
    match &issuer.nickname {
        Some(nickname) => format!("{} ({nickname})", issuer.key_id),
        None => issuer.key_id.clone(),
    }
}

fn print_list(listed: &[Issuer], out: &mut dyn Write) -> io::Result<()> {
    if listed.is_empty() {
        return writeln!(out, "no Issuers are trusted");
    }
    let nickname = |issuer: &Issuer| issuer.nickname.clone().unwrap_or_else(|| "-".to_owned());
    let width = |cells: &mut dyn Iterator<Item = usize>, head: &str| {
        cells.max().unwrap_or(0).max(head.len())
    };
    let ids = width(
        &mut listed.iter().map(|issuer| issuer.key_id.len()),
        "KEY ID",
    );
    let nicknames = width(
        &mut listed.iter().map(|issuer| nickname(issuer).len()),
        "NICKNAME",
    );
    writeln!(out, "{:<ids$}  {:<nicknames$}  ADDED", "KEY ID", "NICKNAME")?;
    for issuer in listed {
        writeln!(
            out,
            "{:<ids$}  {:<nicknames$}  {}",
            issuer.key_id,
            nickname(issuer),
            clock::local(issuer.added_at)
        )?;
    }
    Ok(())
}
