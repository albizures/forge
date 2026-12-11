//! `forge-crew identity`: crew's public key, and replacing its signing key.
use super::{Caller, Stopped};
use crate::{
    failure::{Failure, Word},
    wire::identity::{Key, Rotate},
};
use std::ffi::OsStr;

#[derive(clap::Args)]
#[command(arg_required_else_help = false)]
pub(super) struct Args {
    #[command(subcommand)]
    command: Command,
}

#[derive(clap::Subcommand)]
enum Command {
    /// Print crew's public key (k4.public) and its key id (k4.pid), for the Tools that trust it
    Key,
    /// Replace crew's signing key at once, and print the old and new keys and what to do with them
    Rotate(RotateArgs),
}

#[derive(clap::Args)]
struct RotateArgs {
    #[arg(
        long,
        help = "Say that the Operator asks. Refused when AI_AGENT is set"
    )]
    operator: bool,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    match args.command {
        Command::Key => key(caller),
        Command::Rotate(args) => rotate(&args, caller),
    }
}

fn key(caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let key = caller.client()?.call(&Key {})?;
    caller.show(&key, || format!("{}\n{}\n", key.public_key, key.key_id))
}

/// Every Agent's token stops passing wherever only the old key is trusted, so only the Operator
/// may ask, and never an agent.
fn rotate(args: &RotateArgs, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    if caller.env.contains_key(OsStr::new("AI_AGENT")) {
        return Err(Failure::new(
            Word::OperatorOnly,
            "AI_AGENT is set, so an agent asks, and only the Operator may replace crew's signing key.",
        )
        .into());
    }
    if !args.operator {
        return Err(Failure::new(
            Word::OperatorOnly,
            "only the Operator may replace crew's signing key, and says so with --operator.",
        )
        .hint("forge-crew identity rotate --operator")
        .into());
    }
    let rotated = caller.client()?.call(&Rotate {})?;
    let (old, new) = (&rotated.old, &rotated.new);
    caller.show(&rotated, || {
        format!(
            "replaced crew's signing key. Tokens the old key signed pass wherever it is still trusted.\n\
             old key  {}\n\
             old id   {}\n\
             new key  {}\n\
             new id   {}\n\
             For every Tool that trusts this Issuer, trust the new key, then stop trusting the old one:\n  \
             forge-<tool> trust add {}\n  \
             forge-<tool> trust remove {}\n",
            old.public_key, old.key_id, new.public_key, new.key_id, new.public_key, old.public_key
        )
    })
}
