//! Carries Messages between coding agents on one machine, independently of Forge.
//!
//! [`run`] is the CLI and [`Daemon`] the daemon; the binary only connects them to the process.
#![cfg(unix)]

mod account;
mod blocks;
mod body;
mod build;
mod call;
mod cli;
mod client;
mod clock;
mod daemon;
mod failure;
mod herdr;
mod identity;
mod ids;
mod issuers;
mod limits;
mod name;
mod native;
mod paths;
mod reference;
mod store;
mod trust;
mod waits;
mod wire;

pub use build::Build;
pub use cli::{Invocation, run};
pub use daemon::{Daemon, DaemonConfig};
pub use failure::{Failure, Word};
pub use limits::Limits;
