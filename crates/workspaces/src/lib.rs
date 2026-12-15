//! forge-workspaces: the machine-local Tool that owns Workspace Roots, the Projects in them and
//! their Managed Worktrees.
//!
//! [`run`] is the CLI and [`Daemon`] the daemon; the binary only connects them to the process.
#![cfg(unix)]

mod build;
mod cli;
mod client;
mod clock;
mod daemon;
mod failure;
mod git;
mod ids;
mod layout;
mod limits;
mod linked;
mod paths;
mod repositories;
mod root_links;
mod roots;
mod safety;
mod selection;
mod store;
mod suggest;
mod tracked_links;
mod wire;

pub use build::Build;
pub use cli::{Invocation, run};
pub use daemon::{Daemon, DaemonConfig};
pub use failure::{Failure, Word};
pub use limits::Limits;
