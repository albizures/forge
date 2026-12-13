//! The Index.
use super::{Caller, Stopped};
use crate::wire::index::ShowIndex;

#[derive(clap::Args)]
pub(super) struct Args {
    /// A Project whose Memories to load beside those that apply everywhere. Repeat it for several
    #[arg(long, value_name = "ID")]
    project: Vec<String>,
}

pub(super) fn run(args: Args, caller: &mut Caller<'_>) -> Result<(), Stopped> {
    let index = caller.client()?.call(&ShowIndex {
        projects: args.project,
    })?;
    caller.show(&index.selection, || index.text)
}
