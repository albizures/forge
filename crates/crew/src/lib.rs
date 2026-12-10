//! forge-crew: the machine-local Tool that starts and stops coding agents in a Place when a Caller
//! asks, and issues each one an Identity Token.
//!
//! [`run`] is the CLI and [`Daemon`] the daemon; the binary only connects them to the process.
#![cfg(unix)]

mod account;
mod build;
mod cli;
mod client;
mod clock;
mod config;
mod daemon;
mod failure;
mod headless;
mod herdr;
mod ids;
mod kind;
mod label;
mod launcher;
mod limits;
mod native;
mod paths;
mod process;
mod signing;
mod store;
mod workshop;
mod wire;

pub use build::Build;
pub use cli::{Invocation, run};
pub use daemon::{Daemon, DaemonConfig};
pub use failure::{Failure, Word};
pub use limits::Limits;
